//! Records-surface enforced purchase scope (`marketingSourceReadScope`).
//! The builder composes the registry fragments in `native_read`; this facade
//! mirrors the retained TS `public/record-purchases` re-export.

pub use super::native_read::{marketing_source_read_scope, SourceReadActor};
