//! Public surface for the executing portal package-obligations fact read
//! and its HTTP ingress. Composition supplies the backend (connection,
//! authority, transaction) and mounts the router.
pub use crate::adapters::package_obligations::{
    PortalPackageObligationFact, portal_package_obligations,
};
pub use crate::adapters::package_obligations_backend::PgPortalPackageObligationsBackend;
pub use crate::adapters::package_obligations_http::{
    PortalPackageObligationsBackend, PortalPackageObligationsFuture,
    PortalPackageObligationsTarget, router_for_holdings,
};
