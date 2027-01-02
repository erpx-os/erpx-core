//! Public surface for the executing portal package-obligations fact read
//! and its HTTP ingress. Composition supplies the backend (connection,
//! authority, transaction) and mounts the router.
pub use crate::package_obligations::adapters::{
    PortalPackageObligationFact, portal_package_obligations,
};
pub use crate::package_obligations::backend::PgPortalPackageObligationsBackend;
pub use crate::package_obligations::http::{
    PortalPackageObligationsBackend, PortalPackageObligationsFuture,
    PortalPackageObligationsTarget, router_for_holdings,
};
