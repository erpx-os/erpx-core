//! Native Legal read-tail r21/r29 purchase-clock contract. Callers supply only
//! the fixed clock name, its composed predicate and the original separator.
pub use crate::adapters::legal_read_tail_r29::{
    LEGAL_READ_TAIL_R29_SOURCES_JSON, LegalReadTailR29Sources, legal_purchase_clock_cte,
    legal_read_tail_r29_sources, render_legal_purchase_clock_exists,
    render_legal_purchase_clock_exists_with_separator,
};
