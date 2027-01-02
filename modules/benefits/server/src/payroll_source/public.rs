//! Native released Benefits payroll-input read port for People payroll.
pub use crate::payroll_source::postgres::PgBenefitsPayrollSource;
pub use crate::payroll_source::application::{
    BenefitsPayrollSourceRepository, payroll_benefit_inputs,
};
pub use crate::payroll_source::domain::{
    BenefitPayrollInputRow, BenefitsPayrollQuery, BenefitsPayrollScope, PAYROLL_SOURCE_LIMIT,
    released_payroll_count, released_payroll_inputs, released_payroll_matches,
};
