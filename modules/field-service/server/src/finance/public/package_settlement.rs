//! Versioned Field-owned settlement decisions for native Commercial consumers.
//! Raw observations remain server-side and do not grant record access.
pub const CONTRACT: &str = "field-service.package-settlement.v1";
pub use crate::finance::adapters::package_settlement::{
    CurrentServicePackageSettlement, ServiceSettlementAgreement, ServiceSettlementIssueEvent,
    ServiceSettlementRelease, ServiceSettlementReservation, ServiceSettlementRows,
    ServiceSettlementVisit, lock_service_package_settlement, read_service_package_settlement,
};
pub use crate::finance::domain::package_settlement::{
    AgreementSettlementFacts, ServiceSettlementFact, ServiceSettlementPackage,
    VisitSettlementFacts, agreement_settlement_fact, visit_settlement_fact,
};
