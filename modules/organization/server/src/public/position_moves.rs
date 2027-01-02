//! Native position-move command contract.
//!
//! Consumers use these named exports; no SQL relation or private adapter type
//! escapes the crate. Scheduling and cancellation are owner commands; applying
//! a scheduled move remains a separate worker task.
pub use crate::position_moves::http::{
    CancelPositionMoveHttpRequest, PositionMoveHttpBackend, PositionMoveHttpFuture,
    PositionMoveHttpState, PositionMoveHttpTarget, PositionMoveListHttpRequest,
    PositionMovePreviewHttpRequest, PositionMoveSubmitHttpRequest, position_moves_router,
};
pub use crate::position_moves::postgres::{
    PgPositionMoveDrain, PgPositionMoves, drain_due_position_moves,
};
pub use crate::position_moves::application::{
    ClaimedPositionMove, DrainFailure, DrainOutcome, FixedClock, PositionMoveDrainRepository,
    PositionMoveFuture, PositionMoveRepository, cancel_position_move, drain_once, position_moves,
    preview_digest, preview_position_move, require_permission, submit_position_move,
};
pub use crate::position_moves::domain::permission_required as position_move_permission_required;
pub use crate::position_moves::domain::position_move_not_found;
pub use crate::position_moves::domain::{
    ExistingLeaveFact, GpoRule, Leave, LeaveAssignmentPlan, LeaveDefault, LeaveImpact,
    LeavePolicyFact, ManagerAssignment, MoveLevel, MoveMember, MoveNode, MovePerson, MovePosition,
    PREVIEW_TTL_MS, PositionMoveFacts, PositionMoveInput, PositionMovePersonWire,
    PositionMovePolicyChangesWire, PositionMovePolicyImpactWire, PositionMovePolicySourceWire,
    PositionMovePreview, PositionMoveRecord, PositionMoveTargetKind, PositionPlacementWire,
    PreparedPositionMove, hash_value, leave_default_recommendation, position_gpo_matches,
    position_move_graph_issues, position_move_leave_impact, prepare_move, scoped,
};
