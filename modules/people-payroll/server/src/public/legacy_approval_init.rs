//! Owner-local legacy approval initialization prep for the
//! expense/leave approval views.
//!
//! [`legacy_approval_init_trigger`] is the retained
//! `initializeLegacyApproval` predicate verbatim (non-excluded
//! record type, `blocked` instance, no steps);
//! [`read_legacy_approval_init_candidate`] runs the detection reads
//! owner-side (latest instance, expense route exclusions, and the
//! pending-state record version via the registered legacy plans);
//! [`prepare_legacy_approval_init`] invokes the composition-bound
//! workflow write behind [`LegacyApprovalInitPort`] only on a ready
//! request — [`UnavailableLegacyApprovalInit`] is the fail-loud
//! default. See the adapter module for the census, the retained
//! write-batch shape the port must execute, and the layering
//! against the purchased-read wrapper hook.
pub use crate::adapters::legacy_approval_init::{
    LegacyApprovalInitCandidate, LegacyApprovalInitFuture, LegacyApprovalInitOutcome,
    LegacyApprovalInitPort, LegacyApprovalInitPreparation, LegacyApprovalInitRequest,
    LegacyApprovalInstanceFacts, UnavailableLegacyApprovalInit, build_legacy_approval_init_request,
    legacy_approval_init_trigger, legacy_approval_pending_state, prepare_legacy_approval_init,
    read_legacy_approval_init_candidate,
};
