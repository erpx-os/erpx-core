//! Canonical input data only, never current authority or a write capability.
pub use crate::work::work_wire::{
    MaintenanceIssuePath, MaintenanceWireFailure, MaintenanceWireIssue,
    normalize_maintenance_change, normalize_maintenance_create,
    normalize_maintenance_preventive_action,
};
pub use crate::preventive::commands::NormalizedMaintenancePreventiveAction;
pub use crate::preventive::input::{
    MaintenancePreventiveAction, MaintenancePreventiveActionInput,
};
pub use crate::work::input::{
    MaintenanceChangeAction, MaintenanceChangeInput, MaintenanceCreateInput, MaintenanceLotInput,
};

pub use crate::work::commands::{
    NormalizedMaintenanceChange, NormalizedMaintenanceCreate,
};
