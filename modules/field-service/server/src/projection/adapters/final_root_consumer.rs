//! Native consumer of the Field final-root projection sources.
//!
//! The fixed source statements in `final_root_projection` are consumed by
//! Customer 360 timeline and Customer Authority duplicate review, which embed
//! the Field agreements/orders in their own cross-owner joins. This port serves
//! the Field-owned part of that composition: the `scoped_service` agreement
//! projection, scoped to one Company (and optional branch/department), built
//! only from a closed `FinalRootProjectionSource`. A caller supplies a scope,
//! never SQL or a relation name, so a late effect cannot change the source of
//! a composed read. The Field TS consumer export is deleted; the remaining
//! Customer 360 TS `scoped_service` copy is that owner's tail to switch here.

use crate::projection::adapters::final_root_projection::{
    CurrentFinalRootProjectionSources, FinalRootProjectionSource,
};
use erpx_platform_shared_server::public::CompanyId;

/// A Field-owned Company scope for the shared customer projections.
///
/// Branch and department are presentation scope only; they never grant access.
/// Their length is bounded so a caller cannot smuggle a large payload into a
/// prepared statement, but their text is otherwise preserved exactly so the
/// native statement matches the retained TS consumer binding semantics.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinalRootConsumerScope {
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl FinalRootConsumerScope {
    pub fn new(
        company_id: CompanyId,
        branch_id: Option<String>,
        department_id: Option<String>,
    ) -> Option<Self> {
        let bounded = |value: &Option<String>| match value {
            None => true,
            Some(s) => !s.is_empty() && s.chars().count() <= 200 && !s.chars().any(|c| c.is_control()),
        };
        if !bounded(&branch_id) || !bounded(&department_id) {
            return None;
        }
        Some(Self {
            company_id,
            branch_id,
            department_id,
        })
    }

    /// The exact Field-owned `scoped_service` composition the shared customer
    /// projections embed. Placeholders are positional (`?`) to match the
    /// retained TS consumer binding order. Only fixed Field SQL is interpolated;
    /// no caller text reaches the statement.
    pub fn scoped_service_sql(&self) -> String {
        format!(
            "SELECT g.id,g.customer_id,g.branch_id,g.department_id FROM ({}) g WHERE g.company_id=? AND (?::text IS NULL OR g.branch_id=?) AND (?::text IS NULL OR g.department_id=?)",
            FinalRootProjectionSource::Agreements.sql()
        )
    }

    /// Binding order for `scoped_service_sql`: company, branch, branch,
    /// department, department. A NULL branch/department widens the scope
    /// without changing the prepared statement shape.
    pub fn scoped_service_args(&self) -> [Option<&str>; 5] {
        let branch = self.branch_id.as_deref();
        let department = self.department_id.as_deref();
        [
            Some(self.company_id.as_str()),
            branch,
            branch,
            department,
            department,
        ]
    }
}

/// The fixed Field event statements a composed consumer may inject, read only
/// from a current final-root witness. The returned strings are Field-owned
/// constants: a caller cannot supply SQL or a relation name.
pub fn final_root_event_sql(
    witness: &CurrentFinalRootProjectionSources,
) -> (&'static str, &'static str) {
    (
        witness.sql(FinalRootProjectionSource::AgreementEvents),
        witness.sql(FinalRootProjectionSource::OrderEvents),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_bounds_count_unicode_scalars() {
        let company = CompanyId::new("company-1").unwrap();
        assert!(FinalRootConsumerScope::new(
            company.clone(),
            Some("ก".repeat(200)),
            Some("😀".repeat(200)),
        )
        .is_some());
        assert!(FinalRootConsumerScope::new(
            company.clone(),
            Some("ก".repeat(201)),
            None,
        )
        .is_none());
        assert!(FinalRootConsumerScope::new(company, None, Some("ก".repeat(201))).is_none());
    }
}
