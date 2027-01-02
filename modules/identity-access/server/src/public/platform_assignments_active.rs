//! Native Platform `assignments/active` owner surface (exact TS wire).
//!
//! Composition implements [`PlatformAssignmentsActivePort`] (session +
//! company-hint + transaction boundaries + key generation) and mounts
//! [`platform_assignments_active_router`] at
//! `/api/v1/platform/assignments/active`. The connection-level cores
//! ([`read_platform_assignment_selected`], [`select_platform_assignment`])
//! are also exported for port implementations that prefer explicit units.

pub use crate::adapters::platform_assignments_active::{
    PlatformAssignmentsActivePort, PlatformAssignmentsActiveTarget, PlatformSelectFuture,
    PlatformSelectInput, PlatformSelectOutcome, PlatformSelectRequest, PlatformSelected,
    PlatformSelectedFuture, platform_assignments_active_router,
    read_platform_assignment_selected, select_platform_assignment,
};
