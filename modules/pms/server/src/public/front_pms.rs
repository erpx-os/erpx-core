//! Front catch-all PMS executors (S4): `pms_workspace` (G20 + G8 detail),
//! `pms_command` (P24) and `booking_change` (P22) over the bound
//! `PmsHttpBackend`. Composition (lead S0) adapts the work-projection
//! `FrontCatchAllBackend` ports to [`PmsFrontExecutor`]; this module
//! mints no authority.
pub use crate::adapters::front_pms::{
    FRONT_PMS_OPERATIONS, FrontWorkspaceSelection, PmsFrontContext, PmsFrontExecutor,
    PmsHttpFrontExecutor, front_booking_change, front_command_gate, front_hotel_record,
    front_mode_workspace, front_pms_command, front_pms_workspace, parse_front_selection,
};
