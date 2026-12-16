//! Native Operations staff-settings writes (level and department head).
pub use crate::adapters::native_staff_settings::{
    cross_owner_port_required, fingerprint, idempotency_conflict, immutable_level_number,
    level_in_use, valid_id, DEPARTMENT_HEAD, LEVEL_ASSIGN, LEVEL_CREATE, LEVEL_IN_USE_SQL,
    LEVEL_UPDATE, ORGANIZATION_SNAPSHOT_SQL,
};
pub use crate::adapters::native_staff_settings_http::{
    router, router_for_holdings, router_for_holdings_with_organization, PgStaffSettingsBackend,
    StaffSettingsBackend, StaffSettingsCommandRequest, StaffSettingsHttpCommand,
    StaffSettingsHttpTarget, StaffSettingsTarget,
};
pub use crate::adapters::native_staff_settings_pg::PgStaffSettingsStore;
pub use crate::application::staff_settings::{
    AssignLevelInput, AssignLevelPlan, HeadInput, SaveLevelInput, SaveLevelPlan, SetHeadPlan,
    StaffSettingsActor, StaffSettingsAuthority, StaffSettingsCommand, StaffSettingsFuture,
    StaffSettingsHandler, StaffSettingsReceipt, StaffSettingsRequest, StaffSettingsStore,
};
pub use crate::application::staff_settings_org::{
    HeadAppointmentRequest, LeaveDefaultRequest, NoStaffOrganizationPort, StaffOrganizationFuture,
    StaffOrganizationPort, StaffOrganizationRequest,
};
