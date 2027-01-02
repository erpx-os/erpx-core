//! Native owner port for the verified-customer portal support-thread read.
//!
//! The PostgreSQL adapter executes the SQL; the HTTP router is the mount point
//! composition binds for the Customer Portal tickets family.

pub use crate::portal_support_threads::http::{
    CUSTOMER_THREADS_PATH, CustomerThreadBackend, CustomerThreadTarget, CustomerThreadsRequest,
    portal_support_threads_router,
};
pub use crate::portal_support_threads::postgres::PgPortalSupportThreads;
pub use crate::portal_support_threads::app::{
    PortalThreadSource, ThreadsFuture, customer_support_threads,
};
pub use crate::portal_support_threads::model::*;
