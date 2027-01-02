//! Records-surface enforced purchase scope (`marketingSourceReadScope`).
//! The builder composes the registry fragments in `native_read`; this facade
//! mirrors the retained TS `public/record-purchases` re-export.

pub use crate::native::adapters::native_read_impl::{marketing_source_read_scope, SourceReadActor};
