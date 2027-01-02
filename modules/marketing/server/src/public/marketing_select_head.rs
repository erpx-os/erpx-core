//! Native Marketing selection-head contract. Callers render only their
//! closed-variant head and tail fragments; the fam3 and fam4 segment
//! accessors beside `selectHead` stay byte-identical to the retired
//! inline text.
pub use crate::workspace::adapters::marketing_select_head::{
    marketing_purchase_rows, marketing_record_scope_surface, marketing_select_head,
    render_marketing_select_head, MarketingSelectHead, PurchaseRowsSpec,
    RecordScopeSurfaceSpec, MARKETING_SELECT_HEAD_JSON,
};
