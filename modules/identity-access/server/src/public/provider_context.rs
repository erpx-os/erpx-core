//! Native Platform provider-context read/select owner surface.
//!
//! Composition mounts [`provider_context_router`] on the private service and
//! implements [`ProviderContextPort`] with one serializable Control
//! transaction per read or selection. The owner owns every SQL statement,
//! authority rule, CAS/receipt/audit effect and business error.

pub use crate::adapters::provider_context::{
    ProviderContextActor, ProviderContextChoice, ProviderContextFuture, ProviderContextPort,
    ProviderContextPublicPort, ProviderContextPublicTarget, ProviderContextSeed,
    ProviderContextSelection, ProviderContextTarget, provider_context_public_router,
    provider_context_router, provider_context_selection, read_provider_context,
    select_provider_context,
};
