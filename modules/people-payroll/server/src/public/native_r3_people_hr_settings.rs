//! Native R3 People HR-settings data port and branch assembly. Composition
//! mounts the landed `native_r3_hr_settings::router` with
//! `HrPorts { data: PgPeopleHrSettings::bind(pool, cross) }`; no TypeScript
//! SQL remains in the People-owned branches.

pub use crate::adapters::native_r3_people_hr_settings::{
    CrossPorts, PgGatedLeaveAdministration, PgHrSettingsDirectoryOptions, PgHrSettingsLifecycle,
    PgHrSettingsRepository, PgLeaveAdministration, PgPeopleHrSettings, PgPurchaseControls,
    PgStaffLevels, PgTemplates, SQL_HOLDING_TEMPLATES_ADOPTED_PG,
};
pub use crate::application::leave_gate::{AuthorityPort, GateFuture};
pub use crate::application::native_r3_people_explorer_detail::GpoRulesPort;
pub use crate::application::native_r3_people_hr_settings::{
    CompanyAuthorityPort, DirectoryOptionsPort, HrSettingsFuture, HrSettingsPorts,
    HrSettingsRepository, IamPort, LeaveAdministrationPort, LeaveDefaultsPort, LifecyclePort,
    OrganizationPort, PurchaseControlsPort, StaffLevelsPort, StaffSettingsPort, TemplatesPort,
    hr_settings_data, now_ms, people_hr_settings_data, people_move_work_impact,
    people_new_person_data, people_position_working_time_data, people_working_time_data,
};
pub use crate::domain::leave_gate::LEAVE_POLICY_PERMISSION;
pub use crate::domain::native_r3_people_hr_settings::{
    HR_SETTINGS_PATH, HrQuery, HrSettingsActor, PEOPLE_HR_TOPICS, bangkok_today,
    configuration_invalid, engagement_not_found, engagement_not_found_impact, full_company,
    hr_settings_forbidden, invalid_hr_setting, normalize_workweek, not_found, parse_query,
    position_not_found, require_permissions, unavailable, valid_id, valid_slug, visible_topics,
};
