//! Scoped JSON codec and fingerprint metadata; none grants authority.
pub use crate::domain::source_ordered_json::{
    ScopedWorkAuthority, SourceOrderedFingerprintActor, SourceOrderedJson, SourceOrderedObject,
    SourceOrderedObjectValue, SourceOrderedValue, source_ordered_fingerprint_metadata,
};
pub use crate::application::commands::source_ordered_command_fingerprint;
