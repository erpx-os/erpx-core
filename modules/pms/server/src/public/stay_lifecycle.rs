//! Native PMS stay-lifecycle command ports and the PostgreSQL owner adapter.
//! Composition supplies the current Account/Actor, Commercial entitlement and
//! the serializable unit; this module mints no authority.
pub use crate::adapters::stay_lifecycle_http::{
    PmsStayLifecycleHttpResponse, decode_stay_lifecycle_command,
};
pub use crate::adapters::stay_lifecycle_postgres::{
    PgPmsStayLifecycleRepository, lock_stay_lifecycle_sources,
};
pub use crate::application::room_board::PmsBoardFuture;
pub use crate::application::stay_lifecycle::{
    PmsStayLifecycleEntitlementPort, PmsStayLifecycleRepository, pms_stay_lifecycle,
    stay_lifecycle_request_hash,
};
pub use crate::domain::stay_lifecycle::{
    MAX_BLOCKS, MAX_ENTRIES, MAX_ID, MAX_MONEY, MAX_PRICES, MAX_REFUNDS, MAX_SEGMENTS, MAX_STAYS,
    MAX_TASKS, MAX_TEXT, PmsStayCheckOutInput, PmsStayGuestInput, PmsStayLifecycleActor,
    PmsStayLifecycleCommand, PmsStayLifecycleFacts, PmsStayLifecycleInput,
    PmsStayLifecycleOperation, PmsStayLifecyclePlan, PmsStayLifecycleResult, PmsStayRefInput,
    PmsStayRouteInput, PmsStayVoidInput, invalid as stay_lifecycle_invalid, plan_stay_lifecycle,
    read_limit as stay_lifecycle_read_limit, record_invalid as stay_lifecycle_record_invalid,
};
