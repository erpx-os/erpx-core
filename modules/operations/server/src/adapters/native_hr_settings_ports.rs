//! Pg-backed Operations ports for people-payroll HR settings
//! (`native_r3_people_hr_settings`): the `company_authority` and
//! `staff_settings` cross-owner legs plus the leave-gate authority leg
//! (`leave_gate::AuthorityPort` at `leave.policy.manage`) consumed by
//! people-payroll's `PgGatedLeaveAdministration`. Every fact executes
//! through the landed [`PgPeopleCorePorts`] reads (retained
//! `requireCompanyAuthority` / `staffSettings`, assignment-bound); no
//! SQL is retyped here. Company-authority denial passes through as the
//! retained 403 `COMPANY_AUTHORITY_REQUIRED`; persistence failures map
//! to the people-payroll HR-settings unavailable error so the route
//! envelope keeps one 503 code.

use super::native_people_core_ports::{
    AuthorityRoles, DEFAULT_AUTHORITY_PERMISSION, PgPeopleCorePorts, company_authority_required,
};
use erpx_people_payroll_server::public::native_r3_people_hr_settings::{
    AuthorityPort, CompanyAuthorityPort, GateFuture, HrSettingsActor, HrSettingsFuture,
    LEAVE_POLICY_PERMISSION, StaffSettingsPort, unavailable,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

fn map_authority_error(error: BusinessError) -> BusinessError {
    if error.code == "COMPANY_AUTHORITY_REQUIRED" {
        error
    } else {
        unavailable()
    }
}

/// Operations `requireCompanyAuthority` for the HR-settings `levels`
/// topic (retained default permission `organization.manage`).
pub struct PgHrSettingsCompanyAuthority {
    ports: PgPeopleCorePorts,
}

impl PgHrSettingsCompanyAuthority {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: PgPeopleCorePorts::new(pool),
        }
    }
}

impl CompanyAuthorityPort for PgHrSettingsCompanyAuthority {
    fn require_company_authority<'a>(
        &'a self,
        actor: &'a HrSettingsActor,
    ) -> HrSettingsFuture<'a, ()> {
        let assignment = actor.assignment_id.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let Some(assignment) = assignment else {
                return Err(company_authority_required());
            };
            self.ports
                .require_company_authority(
                    &assignment,
                    &company,
                    AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                )
                .await
                .map_err(map_authority_error)
        })
    }
}

/// Retained `staffSettings(actor)` for the HR-settings editor branch.
/// A missing assignment binds empty (no assignment row can match), so
/// `canManage` reads false while the company reads still run, exactly
/// as a NULL/empty assignment bind does in TS.
pub struct PgHrSettingsStaffSettings {
    ports: PgPeopleCorePorts,
}

impl PgHrSettingsStaffSettings {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: PgPeopleCorePorts::new(pool),
        }
    }
}

impl StaffSettingsPort for PgHrSettingsStaffSettings {
    fn staff_settings<'a>(
        &'a self,
        actor: &'a HrSettingsActor,
    ) -> HrSettingsFuture<'a, Value> {
        let assignment = actor.assignment_id.clone().unwrap_or_default();
        let company = actor.company_id.clone();
        Box::pin(async move {
            self.ports
                .staff_settings(&assignment, &company)
                .await
                .map_err(|_| unavailable())
        })
    }
}

/// Leave-gate leg 3: operations `requireCompanyAuthority` at
/// `leave.policy.manage` for one assignment, behind people-payroll's
/// `leave_gate::AuthorityPort` for `PgGatedLeaveAdministration`.
pub struct PgHrSettingsLeaveAuthority {
    ports: PgPeopleCorePorts,
}

impl PgHrSettingsLeaveAuthority {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            ports: PgPeopleCorePorts::new(pool),
        }
    }
}

impl AuthorityPort for PgHrSettingsLeaveAuthority {
    fn require_leave_policy(&self, assignment_id: &str, company_id: &str) -> GateFuture<'_, ()> {
        let assignment = assignment_id.to_owned();
        let company = company_id.to_owned();
        Box::pin(async move {
            self.ports
                .require_company_authority(
                    &assignment,
                    &company,
                    AuthorityRoles::Permission(LEAVE_POLICY_PERMISSION),
                )
                .await
                .map_err(map_authority_error)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn authority_denial_passes_through_and_persistence_maps_to_hr_unavailable() {
        let denied = map_authority_error(company_authority_required());
        assert_eq!(denied.code, "COMPANY_AUTHORITY_REQUIRED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let other = map_authority_error(BusinessError::new(
            FailureKind::Unavailable,
            "OPERATIONS_PEOPLE_CORE_PORTS_UNAVAILABLE",
            "x",
        ));
        assert_eq!(other.code, "PEOPLE_PAYROLL_HR_SETTINGS_UNAVAILABLE");
        assert_eq!(other.kind, FailureKind::Unavailable);
    }

    #[test]
    fn leave_permission_is_the_retained_gate_permission() {
        assert_eq!(LEAVE_POLICY_PERMISSION, "leave.policy.manage");
        assert_eq!(DEFAULT_AUTHORITY_PERMISSION, "organization.manage");
    }
}
