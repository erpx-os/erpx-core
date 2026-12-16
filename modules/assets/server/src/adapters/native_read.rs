//! Bind a registered Assets read plan on the caller's own transaction.
//!
//! The adapter only maps caller scope facts onto the exact registered SQL and
//! its ordered bind positions. It never opens a connection, commits, locks, or
//! changes a live TypeScript reader; authority stays with the retained caller.
use crate::public::native_read::{self, BindField, ReadPlan};
use erpx_platform_shared_server::public::BusinessError;

/// Scope facts the live caller already resolved from its WorkContext.
#[derive(Clone, Debug, Default)]
pub struct ReadScope<'a> {
    /// Public Field Service Asset identifier (not a typed `RecordId`).
    pub asset_id: Option<&'a str>,
    pub company_id: Option<&'a str>,
    /// `packageId === 'assets'` from the retained package-obligation caller.
    pub is_base: Option<bool>,
    /// Closed owner record key used by descriptor, source and existence reads.
    pub target_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub user_id: Option<&'a str>,
    pub role: Option<&'a str>,
    /// Nullable scope node; absent binds SQL `NULL`.
    pub branch_id: Option<&'a str>,
    /// Nullable scope node; absent binds SQL `NULL`.
    pub department_id: Option<&'a str>,
    pub finance_asset_id: Option<&'a str>,
    pub witness: Option<&'a str>,
    /// Executive retirements range lower bound, epoch milliseconds.
    pub from_ms: Option<i64>,
    /// Executive retirements range upper bound (exclusive), epoch milliseconds.
    pub to_ms: Option<i64>,
    /// Optional assignment version; absent binds SQL `NULL` behind its guard.
    pub assignment_version: Option<i64>,
    /// Optional role revision; absent binds SQL `NULL` behind its guard.
    pub role_revision: Option<i64>,
    /// Optional work-context session id; absent binds SQL `NULL`.
    pub session_id: Option<&'a str>,
    /// Optional identity version; absent binds SQL `NULL` behind its guard.
    pub identity_version: Option<i64>,
    /// Optional emergency expiry, epoch milliseconds; absent binds SQL `NULL`.
    pub emergency_until: Option<i64>,
    /// Current work-context revision; required on authority variants.
    pub revision: Option<i64>,
    /// Optional HR appointment version; absent binds SQL `NULL`.
    pub hr_appointment_version: Option<i64>,
}

/// A plan ready for the caller to run on its existing SQL snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundPlan {
    pub kind: &'static str,
    pub sql: &'static str,
    /// `None` is a PG `NULL` bind (scope nodes are nullable).
    pub binds: Vec<Option<String>>,
}

fn scope_required(field: BindField) -> BusinessError {
    let message = match field {
        BindField::AssetId => "The Assets read needs the Field Service Asset id.",
        BindField::CompanyId => "The Assets read needs the current Company.",
        BindField::IsBase => "The Assets read needs the package obligation scope.",
        BindField::TargetId => "The Assets read needs the source record id.",
        BindField::AssignmentId => "The Assets read needs the current assignment.",
        BindField::UserId => "The Assets read needs the current user.",
        BindField::Role => "The Assets read needs the current role.",
        BindField::FinanceAssetId => "The Assets read needs the Finance Asset id.",
        BindField::Witness => "The Assets read needs the source witness.",
        BindField::FromMs => "The Assets read needs the range lower bound.",
        BindField::ToMs => "The Assets read needs the range upper bound.",
        BindField::AssignmentVersion => "The Assets read needs an assignment version.",
        BindField::RoleRevision => "The Assets read needs a role revision.",
        BindField::SessionId => "The Assets read needs a session id.",
        BindField::IdentityVersion => "The Assets read needs an identity version.",
        BindField::EmergencyUntil => "The Assets read needs an emergency expiry.",
        BindField::Revision => "The Assets read needs a work-context revision.",
        BindField::HrAppointmentVersion => "The Assets read needs an HR appointment version.",
        BindField::BranchId | BindField::DepartmentId => unreachable!("nullable scope node"),
    };
    BusinessError::invalid("ASSETS_READ_SCOPE_REQUIRED", message)
}

/// Bind `kind` using `scope`, preserving the exact registered SQL and order.
pub fn bind(kind: &str, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let plan: &'static ReadPlan = native_read::plan(kind).ok_or_else(native_read::invalid)?;
    let mut binds = Vec::with_capacity(plan.binds.len());
    for &field in plan.binds {
        let required = |value: Option<&str>| {
            value
                .map(str::to_owned)
                .ok_or_else(|| scope_required(field))
        };
        let value = match field {
            // Nullable scope nodes bind SQL `NULL` when the caller has no node.
            BindField::BranchId => scope.branch_id.map(str::to_owned),
            BindField::DepartmentId => scope.department_id.map(str::to_owned),
            BindField::IsBase => Some(
                scope
                    .is_base
                    .map(|base| base.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
            BindField::AssetId => Some(required(scope.asset_id)?),
            BindField::CompanyId => Some(required(scope.company_id)?),
            BindField::TargetId => Some(required(scope.target_id)?),
            BindField::AssignmentId => Some(required(scope.assignment_id)?),
            BindField::UserId => Some(required(scope.user_id)?),
            BindField::Role => Some(required(scope.role)?),
            BindField::FinanceAssetId => Some(required(scope.finance_asset_id)?),
            BindField::Witness => Some(required(scope.witness)?),
            // Nullable actor-current channels bind SQL `NULL` when absent,
            // behind their `IS NULL OR …` guards (Manufacturing precedent).
            BindField::AssignmentVersion => scope.assignment_version.map(|value| value.to_string()),
            BindField::RoleRevision => scope.role_revision.map(|value| value.to_string()),
            BindField::SessionId => scope.session_id.map(str::to_owned),
            BindField::IdentityVersion => scope.identity_version.map(|value| value.to_string()),
            BindField::EmergencyUntil => scope.emergency_until.map(|value| value.to_string()),
            BindField::HrAppointmentVersion => {
                scope.hr_appointment_version.map(|value| value.to_string())
            }
            BindField::FromMs => Some(
                scope
                    .from_ms
                    .map(|value| value.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
            BindField::ToMs => Some(
                scope
                    .to_ms
                    .map(|value| value.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
            BindField::Revision => Some(
                scope
                    .revision
                    .map(|value| value.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
        };
        binds.push(value);
    }
    Ok(BoundPlan {
        kind: plan.kind,
        sql: plan.sql,
        binds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_read as kinds;

    fn full_scope<'a>() -> ReadScope<'a> {
        ReadScope {
            asset_id: Some("asset-1"),
            company_id: Some("company-1"),
            is_base: Some(true),
            target_id: Some("target-1"),
            assignment_id: Some("assignment-1"),
            user_id: Some("user-1"),
            role: Some("owner"),
            branch_id: None,
            department_id: Some("department-1"),
            finance_asset_id: Some("finance-1"),
            witness: Some("witness-1"),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1"),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    #[test]
    fn every_registered_kind_binds_without_losing_its_plan() {
        for kind in kinds::kinds()
            .chain(kinds::guard_kinds())
            .chain(kinds::lock_kinds())
            .chain(kinds::predicate_kinds())
        {
            let bound = bind(kind, &full_scope()).expect("bindable plan");
            let plan = kinds::plan(kind).unwrap();
            assert_eq!(bound.kind, kind);
            assert_eq!(bound.sql, plan.sql);
            assert_eq!(bound.binds.len(), bound.sql.matches('?').count(), "{kind}");
        }
    }

    #[test]
    fn obligation_binds_preserve_company_and_boolean_order() {
        let bound = bind(kinds::RD_OBLIGATIONS_BASE, &full_scope()).unwrap();
        assert_eq!(bound.binds, vec![Some("company-1".to_owned()), Some("true".to_owned())]);
        let scoped = ReadScope {
            is_base: Some(false),
            ..full_scope()
        };
        assert_eq!(
            bind(kinds::RD_OBLIGATIONS_PREVENTIVE, &scoped)
                .unwrap()
                .binds,
            vec![Some("company-1".to_owned()), Some("false".to_owned())]
        );
    }

    #[test]
    fn nullable_scope_nodes_bind_null_without_requiring_a_value() {
        let bound = bind(kinds::RD_FINANCIAL_PHYSICAL_LINKS, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("company-1".to_owned()),
                Some("finance-1".to_owned()),
                None,
                None,
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
            ]
        );
        let missing = ReadScope {
            finance_asset_id: None,
            ..full_scope()
        };
        assert_eq!(
            bind(kinds::RD_FINANCIAL_PHYSICAL_LINKS, &missing)
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn record_source_binds_follow_the_scope_order() {
        let bound = bind(kinds::RD_RECORD_ASSET_SOURCE, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("target-1".to_owned()),
                Some("company-1".to_owned()),
                None,
                None,
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("owner".to_owned()),
            ]
        );
        for kind in [kinds::RD_RECORD_WORK_SOURCE, kinds::RD_RECORD_PLAN_SOURCE] {
            let bound = bind(kind, &full_scope()).unwrap();
            assert_eq!(bound.binds.len(), 9, "{kind}");
            assert_eq!(bound.sql.matches('?').count(), 9, "{kind}");
        }
    }

    #[test]
    fn retirements_and_actor_current_binds_preserve_order_and_nullability() {
        let retirements = bind(kinds::RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH, &full_scope()).unwrap();
        assert_eq!(
            retirements.binds,
            vec![
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("owner".to_owned()),
                Some("company-1".to_owned()),
                None,
                None,
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
                Some("1704067200000".to_owned()),
                Some("1735689600000".to_owned()),
            ]
        );
        let missing_range = ReadScope {
            from_ms: None,
            ..full_scope()
        };
        assert_eq!(
            bind(kinds::RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT, &missing_range)
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
        let current = bind(kinds::RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR, &full_scope()).unwrap();
        assert_eq!(current.binds.len(), 29);
        assert_eq!(current.binds[0], Some("company-1".to_owned()));
        assert_eq!(current.binds[3], Some("assignment-1".to_owned()));
        assert_eq!(current.binds[6], Some("7".to_owned()));
        assert_eq!(current.binds[7], Some("7".to_owned()));
        assert_eq!(current.binds[8], Some("3".to_owned()));
        assert_eq!(current.binds[10], Some("session-1".to_owned()));
        assert_eq!(current.binds[13], Some("2".to_owned()));
        assert_eq!(current.binds[17], Some("9999999999999".to_owned()));
        assert_eq!(current.binds[19], Some("session-1".to_owned()));
        assert_eq!(current.binds[23], Some("5".to_owned()));
        assert_eq!(current.binds[24], Some("7".to_owned()));
        assert_eq!(current.binds[27], Some("11".to_owned()));
        // Absent nullable actor channels bind SQL NULL; Revision stays required.
        let sparse = ReadScope {
            assignment_version: None,
            role_revision: None,
            session_id: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            ..full_scope()
        };
        let base = bind(kinds::RD_ATTACHMENT_ACTOR_CURRENT_BASE, &sparse).unwrap();
        assert_eq!(base.binds.len(), 19);
        assert_eq!(base.binds[6], None);
        assert_eq!(base.binds[10], None);
        assert_eq!(base.binds[17], None);
        let sparse_authority = bind(kinds::RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY, &sparse).unwrap();
        assert_eq!(sparse_authority.binds.len(), 25);
        assert_eq!(sparse_authority.binds[19], None);
        assert_eq!(sparse_authority.binds[23], Some("5".to_owned()));
        let no_revision = ReadScope {
            revision: None,
            ..full_scope()
        };
        assert_eq!(
            bind(kinds::RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR, &no_revision)
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn required_scope_and_unknown_kind_are_validation_errors() {
        assert_eq!(
            bind("bogus.read", &full_scope()).unwrap_err().code,
            "ASSETS_READ_PLAN_INVALID"
        );
        assert_eq!(
            bind(kinds::RD_FS_ASSET_ATTACHMENT_IMAGE, &ReadScope::default())
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_OBLIGATIONS_BASE, &ReadScope::default())
                .unwrap_err()
                .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
    }
}
