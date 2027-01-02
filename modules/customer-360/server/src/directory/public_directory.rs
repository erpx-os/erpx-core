//! Native Customer 360 customer directory read ports. Composition supplies the
//! current Account session, selected Company/branch/department scope and the
//! serializable Holding transaction; this owner only validates and pages the
//! bounded read.
pub use crate::directory::adapters::PgCustomerDirectoryRead;
pub use crate::directory::application::{
    CustomerDirectoryFuture, CustomerDirectoryRepository, customer_directory,
    customer_directory_page,
};
pub use crate::directory::domain::{
    CustomerDirectoryCursor, CustomerDirectoryEntry, CustomerDirectoryPage, CustomerDirectoryQuery,
    CustomerDirectoryView, MAX_DIRECTORY,
};
pub use crate::timeline::domain::CustomerTimelineActor;
