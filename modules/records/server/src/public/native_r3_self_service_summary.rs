//! Native Records self-service summary read (r15w16 deletion-bound).
pub use crate::adapters::native_r3_self_service_summary::{
    ActorPort, LeavePort, NativeR3SelfServiceSummaryApp, NativeR3SelfServiceSummaryBackend,
    NativeR3SelfServiceSummaryFuture,
    NativeR3SelfServiceSummaryTarget, OvertimePort, PackageMode, PgNextShiftRead, SQL_NEXT_SHIFT_ENFORCED,
    SQL_NEXT_SHIFT_OPEN, ShiftPort, Staff, StaffPort, WorkPort, canonical_destination_link,
    canonical_destination_links, native_r3_self_service_summary_router, next_shift_sql, read_next_shift,
    validate_targets,
};
pub use crate::domain::native_r3_self_service_summary::{
    ACTIONS, CONTRACT_VERSION, LeaveFacts, LeaveOutcome, NextShift, OvertimeFacts, OvertimeOutcome,
    SOURCE_LABELS, STAFF_LINK_MESSAGE, SelfServiceActor, SelfServiceSummary, ShiftOutcome,
    SourceFailure, WorkFacts, WorkItemFacts, WorkOutcome, assemble, configuration_invalid,
    is_my_action, not_found, request_invalid, unavailable, work_count_for, work_count_header,
};
