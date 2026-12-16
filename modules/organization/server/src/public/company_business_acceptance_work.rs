//! Public Organization Company-business-acceptance work-rows port for
//! Work Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`CompanyBusinessAcceptanceWorkActor`], calls
//! [`read_company_business_acceptance_work_rows`] on the caller's
//! connection, and maps each row through
//! [`company_business_acceptance_work_item`]. Beta/module applicability
//! stays with the WP job construction (the owner read also denies beta
//! actors itself).
pub use crate::adapters::company_business_acceptance_work::{
    COMPANY_BUSINESS_ACCEPTANCE_WORK_TYPE, CompanyBusinessAcceptanceWorkActor,
    CompanyBusinessAcceptanceWorkItem, CompanyBusinessAcceptanceWorkQueue,
    CompanyBusinessAcceptanceWorkRow, company_business_acceptance_work_item,
    read_company_business_acceptance_work_rows,
};
