//! Public Learning record-source scope facade. Renders the enforced
//! records-surface fragment from typed actor facts; composition owns the
//! enforcement-mode gate, the history reads and the scheduled render.
pub use crate::adapters::record_scope::{
    LEARNING_SOURCE_CAPABILITIES, LEARNING_SOURCE_SCOPE_BIND_COUNT, LearningRecordScopeActor,
    LearningSourceScopeSurface, learning_source_read_scope, learning_source_read_scope_for_surface,
};
