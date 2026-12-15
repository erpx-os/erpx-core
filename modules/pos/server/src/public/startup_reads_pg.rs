//! Production Pg ports for the POS startup prerequisites/mapping reads.
pub use crate::adapters::startup_reads_pg::{
    PREREQ_MONEY_SQL, PREREQ_PERIODS_SQL, PREREQ_RATES_SQL, PgStartupMappingPort,
    PgStartupPrerequisitesPort, require_finance_authority,
};
