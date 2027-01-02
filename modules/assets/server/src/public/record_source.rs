//! Owning source facts only. Caller retains selected IAM, scope and purchase proofs.
pub const CONTRACT_VERSION: &str = "records.source-facts.v1";
pub use crate::sources::record::{
    CurrentRecordSource, lock_record_sources, read_record_source,
};
