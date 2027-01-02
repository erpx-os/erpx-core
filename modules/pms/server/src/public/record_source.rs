pub const CONTRACT_VERSION: &str = "pms.records-source.v1";
pub use crate::adapters::record_source::{
    CurrentRecordSource, PmsRecordSourceLink, PmsRecordVisible, PmsSocialLinkedSource,
    lock_record_sources, pms_record_source_visible, read_pms_social_linked_sources,
    read_record_source,
};
pub use crate::domain::record_source::{source_allowed, source_title};
