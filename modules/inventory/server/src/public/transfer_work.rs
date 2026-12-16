//! Public Inventory transfer work-rows port for Work Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`TransferWorkActor`], resolves the aggregate
//! `transferSourceAccess` axes on the caller's connection, and
//! calls [`read_transfer_work_rows`]; the retained presentation is
//! the WP `transfer_items` mapper. Beta/module applicability
//! stays with the WP job construction.
pub use crate::adapters::transfer_work::{
    TRANSFER_WORK_TYPE, TransferSourceAccess, TransferWorkActor, TransferWorkRow,
    read_transfer_work_rows,
};
