//! Fixed Marketing caller-unit guard registry.
//!
//! A guard is a byte-exact boolean condition the retired TypeScript assertion
//! built. The owner returns only the condition; the caller hands it to the
//! unchanged Workflow assertion writer and executes it on its own open unit.
//! No caller SQL, no values and no connection cross this transport.
use super::native_read::{ReadScope, bind_fields};
use crate::native::adapters::native_read_impl::{
    BindField, PLAN_ATTACHMENT_REVIEWER_GUARD, PLAN_FILE_AUTHORITY_GUARD,
};
use erpx_platform_shared_server::public::BusinessError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuard {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
    pub binds: &'static [BindField],
}

pub const GUARD_ATTACHMENT_ASSET_VERSION: &str = "marketing_guard_attachment_asset_version";
pub const GUARD_ATTACHMENT_CAMPAIGN_VERSION: &str =
    "marketing_guard_attachment_campaign_version";
pub const GUARD_FORM_CONTENT_EXISTS: &str = "marketing_guard_form_content_exists";
pub const GUARD_MODULE_MEMBER_EXISTS: &str = "marketing_guard_module_member_exists";
pub const GUARD_ATTACHMENT_REVIEWER: &str = "marketing_guard_attachment_reviewer";
pub const GUARD_FILE_AUTHORITY: &str = "marketing_guard_file_authority";

const GUARD_ATTACHMENT_ASSET_VERSION_CONDITION: &str =
    "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)";
const GUARD_ATTACHMENT_CAMPAIGN_VERSION_CONDITION: &str =
    "EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)";
const GUARD_FORM_CONTENT_EXISTS_CONDITION: &str =
    "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)";
const GUARD_MODULE_MEMBER_EXISTS_CONDITION: &str =
    "EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)))";

const GUARDS: &[NativeGuard] = &[
    NativeGuard {
        kind: GUARD_ATTACHMENT_ASSET_VERSION,
        condition: GUARD_ATTACHMENT_ASSET_VERSION_CONDITION,
        bind_count: 3,
        binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    },
    NativeGuard {
        kind: GUARD_ATTACHMENT_CAMPAIGN_VERSION,
        condition: GUARD_ATTACHMENT_CAMPAIGN_VERSION_CONDITION,
        bind_count: 3,
        binds: &[
            BindField::CampaignId,
            BindField::CompanyId,
            BindField::Version,
        ],
    },
    NativeGuard {
        kind: GUARD_FORM_CONTENT_EXISTS,
        condition: GUARD_FORM_CONTENT_EXISTS_CONDITION,
        bind_count: 3,
        binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    },
    NativeGuard {
        kind: GUARD_MODULE_MEMBER_EXISTS,
        condition: GUARD_MODULE_MEMBER_EXISTS_CONDITION,
        bind_count: 1,
        binds: &[BindField::AssignmentId],
    },
    NativeGuard {
        kind: GUARD_ATTACHMENT_REVIEWER,
        condition: PLAN_ATTACHMENT_REVIEWER_GUARD,
        bind_count: 9,
        binds: &[
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::CompanyId,
            BindField::BranchId,
            BindField::DepartmentId,
        ],
    },
    NativeGuard {
        kind: GUARD_FILE_AUTHORITY,
        condition: PLAN_FILE_AUTHORITY_GUARD,
        bind_count: 6,
        binds: &[
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::CompanyId,
            BindField::BranchId,
            BindField::DepartmentId,
        ],
    },
];

pub fn guard(kind: &str) -> Option<&'static NativeGuard> {
    GUARDS.iter().find(|entry| entry.kind == kind)
}

pub fn is_guard(kind: &str) -> bool {
    guard(kind).is_some()
}

pub fn plan(kind: &str) -> Result<&'static NativeGuard, BusinessError> {
    guard(kind).ok_or_else(invalid)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_GUARD_PLAN_INVALID",
        "Review the Marketing owner guard plan.",
    )
}

pub fn bind_guard(
    kind: &str,
    scope: &ReadScope<'_>,
) -> Result<Vec<Option<String>>, BusinessError> {
    let entry = plan(kind)?;
    let binds = bind_fields(entry.binds, scope)?;
    if binds.len() != entry.bind_count {
        return Err(invalid());
    }
    Ok(binds)
}

/// One fixed owner-planned caller-unit write statement. Unlike a guard
/// condition, the statement itself is returned; the caller prepares and runs
/// it on its own open unit, so execution stays deferred until the caller's
/// batch boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub binds: &'static [BindField],
}

pub const STATEMENT_ATTACHMENT_ASSET_VERSION_STEP: &str =
    "marketing_attachment_asset_version_step";

const STATEMENT_ATTACHMENT_ASSET_VERSION_STEP_SQL: &str =
    "UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?";

pub const STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP: &str =
    "marketing_attachment_campaign_version_step";

const STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP_SQL: &str =
    "UPDATE marketing_campaigns SET version=version+1 WHERE id=? AND company_id=? AND version=?";

const STATEMENTS: &[NativeStatement] = &[
    NativeStatement {
        kind: STATEMENT_ATTACHMENT_ASSET_VERSION_STEP,
        sql: STATEMENT_ATTACHMENT_ASSET_VERSION_STEP_SQL,
        bind_count: 4,
        binds: &[
            BindField::NowMs,
            BindField::AssetId,
            BindField::CompanyId,
            BindField::Version,
        ],
    },
    NativeStatement {
        kind: STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP,
        sql: STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP_SQL,
        bind_count: 3,
        binds: &[
            BindField::CampaignId,
            BindField::CompanyId,
            BindField::Version,
        ],
    },
];

pub fn statement(kind: &str) -> Option<&'static NativeStatement> {
    STATEMENTS.iter().find(|entry| entry.kind == kind)
}

pub fn is_statement(kind: &str) -> bool {
    statement(kind).is_some()
}

pub fn statement_plan(kind: &str) -> Result<&'static NativeStatement, BusinessError> {
    statement(kind).ok_or_else(statement_invalid)
}

pub fn statement_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_STATEMENT_PLAN_INVALID",
        "Review the Marketing owner statement plan.",
    )
}

pub fn bind_statement(
    kind: &str,
    scope: &ReadScope<'_>,
) -> Result<Vec<Option<String>>, BusinessError> {
    let entry = statement_plan(kind)?;
    let binds = bind_fields(entry.binds, scope)?;
    if binds.len() != entry.bind_count {
        return Err(statement_invalid());
    }
    Ok(binds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guard_is_an_exact_boolean_condition() {
        assert_eq!(GUARDS.len(), 6);
        for entry in GUARDS {
            assert!(
                entry.condition.starts_with("EXISTS(SELECT 1 FROM ")
                    || entry.condition.starts_with("(SELECT "),
                "{}",
                entry.kind
            );
            assert_eq!(
                entry.condition.matches('?').count(),
                entry.bind_count,
                "{}",
                entry.kind
            );
            assert!(guard(entry.kind).is_some(), "{}", entry.kind);
        }
        assert_eq!(guard("marketing_guard_unknown"), None);
    }

    #[test]
    fn retired_attachment_and_form_guards_are_byte_identical() {
        assert_eq!(
            plan(GUARD_ATTACHMENT_ASSET_VERSION).unwrap().condition,
            "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(
            plan(GUARD_ATTACHMENT_CAMPAIGN_VERSION).unwrap().condition,
            "EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(
            plan(GUARD_FORM_CONTENT_EXISTS).unwrap().condition,
            "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)"
        );
        assert_eq!(
            plan(GUARD_MODULE_MEMBER_EXISTS).unwrap().condition,
            "EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)))"
        );
        assert_eq!(plan(GUARD_ATTACHMENT_REVIEWER).unwrap().condition, "(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.review')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id))) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review)");
        assert_eq!(plan(GUARD_FILE_AUTHORITY).unwrap().condition, "(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_scope)");
        let reviewer = plan(GUARD_ATTACHMENT_REVIEWER).unwrap();
        assert!(reviewer.condition.starts_with("(SELECT (EXISTS(SELECT 1 FROM assignments g"));
        assert!(reviewer.condition.ends_with(" marketing_file_review)"));
        assert_eq!(reviewer.bind_count, 9);
        let file = plan(GUARD_FILE_AUTHORITY).unwrap();
        assert!(file.condition.starts_with("(SELECT EXISTS(SELECT 1 FROM assignments g"));
        assert!(file.condition.ends_with(" marketing_file_scope)"));
        assert_eq!(file.bind_count, 6);
    }

    #[test]
    fn unknown_guard_fails_closed() {
        assert_eq!(
            plan("marketing_guard_unknown").unwrap_err().code,
            "MARKETING_GUARD_PLAN_INVALID"
        );
        assert!(!is_guard("marketing_guard_unknown"));
    }

    #[test]
    fn attachment_asset_version_step_is_the_exact_cas_update() {
        assert_eq!(STATEMENTS.len(), 2);
        let entry = statement_plan(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP).unwrap();
        assert_eq!(entry.kind, "marketing_attachment_asset_version_step");
        assert_eq!(
            entry.sql,
            "UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?"
        );
        assert_eq!(entry.bind_count, 4);
        assert_eq!(entry.sql.matches('?').count(), 4);
        assert_eq!(entry.sql.matches('?').count(), entry.bind_count);
        assert!(entry.sql.starts_with("UPDATE marketing_assets SET version=version+1,updated_at=?"));
        assert!(entry.sql.ends_with(" WHERE id=? AND company_id=? AND version=?"));
        assert_eq!(statement(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP), Some(entry));
        assert!(is_statement(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP));
        assert!(!is_statement(GUARD_ATTACHMENT_ASSET_VERSION));
        assert!(!is_guard(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP));
        assert_eq!(
            statement_plan("marketing_statement_unknown").unwrap_err().code,
            "MARKETING_STATEMENT_PLAN_INVALID"
        );
        assert!(!is_statement("marketing_statement_unknown"));
    }

    #[test]
    fn attachment_campaign_version_step_is_the_exact_cas_update() {
        let entry = statement_plan(STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP).unwrap();
        assert_eq!(entry.kind, "marketing_attachment_campaign_version_step");
        assert_eq!(
            entry.sql,
            "UPDATE marketing_campaigns SET version=version+1 WHERE id=? AND company_id=? AND version=?"
        );
        assert_eq!(entry.bind_count, 3);
        assert_eq!(entry.sql.matches('?').count(), 3);
        assert_eq!(entry.sql.matches('?').count(), entry.bind_count);
        assert!(entry.sql.starts_with("UPDATE marketing_campaigns SET version=version+1"));
        assert!(entry.sql.ends_with(" WHERE id=? AND company_id=? AND version=?"));
        assert!(!entry.sql.contains("updated_at=?"));
        assert_eq!(statement(STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP), Some(entry));
        assert!(is_statement(STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP));
        assert!(!is_statement(GUARD_ATTACHMENT_CAMPAIGN_VERSION));
        assert!(!is_guard(STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP));
    }

    #[test]
    fn guard_and_statement_binds_follow_full_scope_order() {
        let scope = ReadScope {
            asset_id: Some("asset-1"),
            company_id: Some("company-1"),
            version: Some(3),
            campaign_id: Some("campaign-1"),
            assignment_id: Some("assignment-1"),
            user_id: Some("user-1"),
            role: Some("owner"),
            branch_id: None,
            department_id: Some("department-1"),
            now_ms: Some(1_700_000_000_000),
            ..ReadScope::default()
        };
        let some = |value: &str| Some(value.to_owned());
        assert_eq!(
            bind_guard(GUARD_ATTACHMENT_ASSET_VERSION, &scope).unwrap(),
            vec![some("asset-1"), some("company-1"), some("3")]
        );
        assert_eq!(
            bind_guard(GUARD_ATTACHMENT_CAMPAIGN_VERSION, &scope).unwrap(),
            vec![some("campaign-1"), some("company-1"), some("3")]
        );
        assert_eq!(
            bind_guard(GUARD_FORM_CONTENT_EXISTS, &scope).unwrap(),
            vec![some("asset-1"), some("company-1"), some("3")]
        );
        assert_eq!(
            bind_guard(GUARD_MODULE_MEMBER_EXISTS, &scope).unwrap(),
            vec![some("assignment-1")]
        );
        assert_eq!(
            bind_guard(GUARD_ATTACHMENT_REVIEWER, &scope).unwrap(),
            vec![
                some("assignment-1"),
                some("user-1"),
                some("owner"),
                some("assignment-1"),
                some("user-1"),
                some("owner"),
                some("company-1"),
                None,
                some("department-1"),
            ]
        );
        assert_eq!(
            bind_guard(GUARD_FILE_AUTHORITY, &scope).unwrap(),
            vec![
                some("assignment-1"),
                some("user-1"),
                some("owner"),
                some("company-1"),
                None,
                some("department-1"),
            ]
        );
        assert_eq!(
            bind_statement(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP, &scope).unwrap(),
            vec![
                some("1700000000000"),
                some("asset-1"),
                some("company-1"),
                some("3")
            ]
        );
        assert_eq!(
            bind_statement(STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP, &scope).unwrap(),
            vec![some("campaign-1"), some("company-1"), some("3")]
        );
        for entry in GUARDS {
            assert_eq!(entry.binds.len(), entry.bind_count, "{}", entry.kind);
            assert_eq!(
                entry.condition.matches('?').count(),
                entry.bind_count,
                "{}",
                entry.kind
            );
        }
        for entry in STATEMENTS {
            assert_eq!(entry.binds.len(), entry.bind_count, "{}", entry.kind);
        }
        assert_eq!(
            bind_guard(GUARD_ATTACHMENT_ASSET_VERSION, &ReadScope::default())
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
        assert!(bind_statement(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP, &scope).is_ok());
        let without_now = ReadScope {
            now_ms: None,
            ..scope.clone()
        };
        assert_eq!(
            bind_statement(STATEMENT_ATTACHMENT_ASSET_VERSION_STEP, &without_now)
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
    }
}
