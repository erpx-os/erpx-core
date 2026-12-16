//! Pure gate facts for the retained people-core leave administration read
//! (`leaveAdministration`, TS `leave-self-service.ts`): the workforce
//! purchase capability/purpose, the inner `leave.policy.manage` permission,
//! the two byte-exact denial errors, and the per-mode leg plan. No SQL or
//! I/O lives here; `application::leave_gate` runs the legs over ports and
//! composition supplies the cross-owner authority port and the ungated
//! inner read (spec: r13r29 §4, Option A + A2).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// TS `withWorkforcePurchasedRead` capability (`workforce-purchases.ts`):
/// `checkPurchasedCapability(..., { capability: "people.workforce",
/// purpose: "history" })`.
pub const WORKFORCE_CAPABILITY: &str = "people.workforce";

/// Inner gate permission (`application/leave-self-service.ts`):
/// `requireCompanyAuthority(context, 'leave.policy.manage')`.
pub const LEAVE_POLICY_PERMISSION: &str = "leave.policy.manage";

/// The `WorkContext` fields the two retained purchase legs bind, in SQL
/// bind order. `None` binds SQL NULL and fails closed to a miss; values
/// are never synthesized.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GateActor {
    pub assignment_id: Option<String>,
    pub user_id: String,
    pub role: Option<String>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Retained `requirePeopleCurrentAuthority` miss
/// (`people-purchases.ts`): 403 `PEOPLE_ACCESS_CHANGED`.
pub fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PEOPLE_ACCESS_CHANGED",
        "Choose a current authorized People work role.",
    )
}

/// Retained `requireCompanyAuthority` denial (operations
/// `company_authority_required`): 403 `COMPANY_AUTHORITY_REQUIRED`.
pub fn authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "A company-authorized HR administrator or owner is required.",
    )
}

/// People-core read unavailable (503): persistence/conversion failures on
/// the gate legs surface with the owner code, never a bare SQL error.
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_R3_CORE_READ_UNAVAILABLE",
        "The native People core service is unavailable.",
    )
}

/// Which legs run for one enforcement mode, in TS execution order:
/// purchase legs outside (`withWorkforcePurchasedRead`), company
/// authority inside. `disabled` skips the purchase legs whole (no facts
/// read) but the inner authority gate still runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Plan {
    pub purchase: bool,
    pub authority: bool,
}

pub fn plan(enforcement_disabled: bool) -> Plan {
    Plan {
        purchase: !enforcement_disabled,
        authority: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_are_byte_exact() {
        assert_eq!(WORKFORCE_CAPABILITY, "people.workforce");
        assert_eq!(LEAVE_POLICY_PERMISSION, "leave.policy.manage");
    }

    #[test]
    fn denial_errors_are_byte_exact() {
        let error = access_changed();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PEOPLE_ACCESS_CHANGED");
        assert_eq!(
            error.message,
            "Choose a current authorized People work role."
        );

        let error = authority_required();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert_eq!(
            error.message,
            "A company-authorized HR administrator or owner is required."
        );

        let error = unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PEOPLE_PAYROLL_R3_CORE_READ_UNAVAILABLE");
    }

    #[test]
    fn plan_skips_purchase_only_when_disabled() {
        assert_eq!(
            plan(true),
            Plan {
                purchase: false,
                authority: true
            }
        );
        assert_eq!(
            plan(false),
            Plan {
                purchase: true,
                authority: true
            }
        );
    }
}
