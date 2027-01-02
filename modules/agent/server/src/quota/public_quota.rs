//! Bounded per-Company AI quota reservation/finish contracts.
pub use crate::quota::quota_postgres::{PgCompanyQuota, QuotaError};
pub use crate::quota::application_quota::{
    CompanyQuotaPorts, finish_company_quota, reserve_company_quota,
};
pub use crate::quota::domain_quota::{
    AiRatedCostPlusCharge, FundingSource, QuotaFinish, QuotaOutcome, QuotaReservation,
    quota_exhausted,
    reservation_unavailable,
};
