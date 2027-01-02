//! Native Planning package-obligation use case.
//!
//! The port re-checks the closed scope, reads the registered fact snapshot on
//! the caller's already-open unit and shapes the report. Source locking, the
//! commercial settlement ledger and any commit stay with the caller, exactly
//! as the retained TS read assumes them.
use crate::package_obligations::domain_package_obligations::{
    PackageObligationFact, PackageObligationInput, PackageObligationReport, build_report,
    full_obligation, require_planning_package_scope,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type PackageObligationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Facts port: the adapter runs the registered `package.obligations` plan for
/// the already-authorized Company on the caller's transaction.
pub trait PackageObligationRepository: Send {
    fn facts<'a>(
        &'a mut self,
        company_id: &'a str,
        full: bool,
    ) -> PackageObligationFuture<'a, Vec<PackageObligationFact>>;
}

/// Read the current Manufacturing Planning package obligations and digest the
/// snapshot into the retained report.
pub async fn read_package_obligations<R: PackageObligationRepository>(
    input: &PackageObligationInput,
    repository: &mut R,
) -> Result<PackageObligationReport, BusinessError> {
    require_planning_package_scope(
        &input.company_id,
        &input.package_id,
        input.package_version,
        &input.module_id,
        input.now,
    )?;
    let facts = repository
        .facts(&input.company_id, full_obligation(&input.package_id))
        .await?;
    build_report(input, &facts)
}
