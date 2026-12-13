//! Native Legal package-obligation settlement executor. Composition calls
//! the lock before the read on the settlement connection; there is no HTTP
//! route for this arm.
pub use crate::adapters::package_obligations::{
    LEGAL_PACKAGE_OBLIGATION_MODULE, LEGAL_PACKAGE_OBLIGATION_PACKAGE,
    LEGAL_PACKAGE_OBLIGATION_VERSION, LegalPackageObligationFact,
    LegalPackageObligationObservation, legal_package_obligation_lock_sql,
    legal_package_obligation_outstanding, legal_package_obligation_revision,
    lock_legal_package_obligation_sources, read_legal_package_obligations,
};
