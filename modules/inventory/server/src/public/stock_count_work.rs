//! Public Inventory stock-count work-rows port for Work Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`StockCountWorkActor`], resolves the aggregate
//! `countSourceAccess` axes + current-assignment verdict on the
//! caller's connection, and calls [`read_stock_count_work_rows`];
//! per-row marked-source axis overrides are composition-side (see
//! the adapter docs). Beta/module applicability stays with the WP
//! job construction.
pub use crate::adapters::stock_count_work::{
    STOCK_COUNT_WORK_TYPE, StockCountSourceAccess, StockCountWorkActor, StockCountWorkRow,
    read_stock_count_work_rows, stock_count_work_plan_kind, stock_count_work_probe_kind,
};
