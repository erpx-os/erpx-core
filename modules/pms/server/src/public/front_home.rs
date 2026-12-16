//! Front catch-all PMS home executors (S5): `pms_home_read` /
//! `pms_home_write` over [`PmsHomePorts`], for lead S0 composition
//! binding to the work-projection ports.
pub use crate::adapters::front_home::{
    HOTEL_SOURCES_PAGE, HomePostsQuery, HotelMoneyRow, HotelSourceRow, MAX_SAFE_VERSION,
    PmsHomeContext, PmsHomeExecutor, PmsHomeFuture, PmsHomePorts, PortsPmsHomeExecutor,
    ReadablePostScope, TASK_PAGE_SIZE, TaskCountRow, front_pms_home_read, front_pms_home_write,
};
