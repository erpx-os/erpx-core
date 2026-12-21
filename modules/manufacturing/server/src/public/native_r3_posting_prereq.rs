//! Public surface for the native R3 Manufacturing posting-setup prerequisites
//! branch. Composition mounts the router and supplies the Account session,
//! Company scope, Finance authority, purchased admission, locks, `contextKey`
//! and the complete retained view; consumers never import adapter internals.
pub use crate::adapters::native_r3_posting_prereq_http::{
    PrereqHttpBackend, PrereqHttpFuture, PrereqHttpRequest, PrereqHttpResponse, PrereqHttpTarget,
    prerequisites_router,
};
pub use crate::adapters::native_r3_posting_prereq_read::{
    PERIODS_SQL, PgPostingPrereqRead, RATES_SQL, posting_prereq_in_unit,
};
pub use crate::application::native_r3_posting_prereq::{
    PrereqFuture, PrereqRepository, posting_prerequisites,
};
pub use crate::domain::native_r3_posting_prereq::project_prerequisites;
