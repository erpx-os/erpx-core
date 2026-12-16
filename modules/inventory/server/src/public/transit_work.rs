//! Public Inventory transit work-rows port for Work Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`TransitWorkActor`], resolves the `transferSourceAccess` axes on the
//! caller's connection, and calls [`read_transit_work_rows`]; the retained
//! `transitWorkItem` presentation is [`transit_work_item`]. Beta/module
//! applicability stays with the WP job construction.
pub use crate::adapters::transit_work::{
    TRANSIT_LIST_KIND, TRANSIT_WORK_TYPE, TransitSourceAccess, TransitWorkActor, TransitWorkItem,
    TransitWorkQueue, TransitWorkRow, due_at_millis, parse_pending_loss_authors,
    read_transit_work_rows, transit_work_item,
};
