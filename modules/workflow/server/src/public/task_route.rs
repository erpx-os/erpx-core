//! Public workflow task-route port (`taskRoute`).
//!
//! Composition binds [`TaskDepartmentRoutePort`] 1:1 from the
//! Organization owner's `staff_department_route` fact and calls
//! [`task_route`] for step/check/blocked-reason computation at
//! task open time.
pub use crate::adapters::task_route::{
    TaskDepartmentRouteFact, TaskDepartmentRoutePort, TaskRoute, TaskRouteScope, task_route,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "workflow.task-route.v1";
