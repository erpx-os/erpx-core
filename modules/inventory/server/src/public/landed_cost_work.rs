//! Public Inventory landed-cost work-rows port for Work Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`LandedCostWorkActor`], resolves the `landedCostSourceAccess` axes
//! on the caller's connection, and calls [`read_landed_cost_work_rows`];
//! the retained `landedCostWork` presentation is
//! [`landed_cost_work_item`]. Beta/module applicability stays with the
//! WP job construction.
pub use crate::adapters::landed_cost_work::{
    LANDED_COST_WORK_ROWS_KIND, LANDED_COST_WORK_TYPE, LandedCostSourceAccess,
    LandedCostWorkActionKind, LandedCostWorkActor, LandedCostWorkItem, LandedCostWorkQueue,
    LandedCostWorkRow, due_at_millis, landed_cost_work_item, minor_to_decimal,
    read_landed_cost_work_rows,
};
