//! Native Finance dimension create command.
pub use crate::adapters::dimension_create::{
    DimensionCreateInput, DimensionCreateResult, DimensionValueInput,
    FinanceDimensionCreateActor, FinanceDimensionCreateFacts, create_dimension,
    lock_dimension_create_sources, validate_dimension_input,
};
