//! Public owner port for the native anonymous Marketing public-form presentation.
//!
//! Stable re-exports for composition. The pool-backed unit is the authority;
//! the HTTP router is mounted by composition behind the purchase witness.
//! No TypeScript implementation backs this operation.

pub use crate::public_forms::adapters::native_public_presentation::postgres::{CONTENT_SQL, FORM_SQL, MEDIA_SQL};
pub use crate::public_forms::adapters::native_public_presentation::{
    form_value, load, load_on_connection, presentation_value, provider_on_connection,
    provider_value, router, router_unmounted, Backend, ContentRow, MediaRow, PgBackend, PgUnit,
    PresentationFuture, ProviderRow, Target, Unit,
};
