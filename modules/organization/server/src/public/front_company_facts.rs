//! Public owner port for the Front company facts
//! (`frontCompanyFacts`): brand by slug and branch/department/actor
//! slug resolution over the Organization owner statements. Composition
//! binds one [`PgFrontCompanyFacts`] over the registered Holding pools.

pub use crate::front_company_facts::adapter::{
    FrontBranchDepartmentSlug, FrontCompanyBrandFact, PgFrontCompanyFacts,
};
