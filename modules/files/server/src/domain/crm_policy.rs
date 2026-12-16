//! Pure Files policy for CRM account/opportunity attachment targets.
//!
//! Rust port of the CRM branches in the TypeScript dispatcher
//! `application/attachments/policy.ts` (`crmAccountAttachmentScope` /
//! `crmOpportunityAttachmentScope`): the purpose-selected permission
//! (`commerce.read` for reads, otherwise `commerce.sales`) is checked
//! first, then the owner row is read through the application port
//! (see `crate::application::crm_policy`), then — for opportunities
//! only — the current-owner/eligible write rule. The owner reads
//! themselves carry the Sales-scope visibility predicates (account:
//! creator or a lead in the actor's Branch/Department; opportunity:
//! lead Branch/Department), so this layer never re-checks scope. No
//! owner SQL lives in this module.
//!
//! The actor permission list is the caller's *current* effective
//! intersection (TypeScript `hasPermission`), supplied by composition
//! from the retained assignment. It is never a request claim. Failure
//! codes and messages are exact; the `FailureKind` mapping is
//! 403 -> Forbidden, 404 -> NotFound.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Attachment operation, mirroring the TypeScript `AttachmentOperation`
/// union. Every non-`read` operation follows the TypeScript write branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl Operation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// One of the two CRM target types the TypeScript branch routes here.
/// Any other target type is not handled here and the caller falls
/// through to the next branch (TypeScript returns `null` from the
/// internal policies and never enters this branch).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrmTargetKind {
    CrmAccount,
    CrmOpportunity,
}

impl CrmTargetKind {
    /// Registered Files target type spelling.
    pub fn target_type(self) -> &'static str {
        match self {
            Self::CrmAccount => "crm_account",
            Self::CrmOpportunity => "crm_opportunity",
        }
    }
}

/// Pure target routing for the CRM branches.
pub fn target_kind(target_type: &str) -> Option<CrmTargetKind> {
    match target_type {
        "crm_account" => Some(CrmTargetKind::CrmAccount),
        "crm_opportunity" => Some(CrmTargetKind::CrmOpportunity),
        _ => None,
    }
}

/// Current selected-work actor facts the CRM branches need. `branch_id`
/// / `department_id` are the selected work scope passed verbatim into
/// the owner-read binds; `permissions` is the current effective list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrmActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl CrmActor {
    /// Current effective permission check (TypeScript `hasPermission`).
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// CRM account row projected to the facts the branch reads (TypeScript
/// `readCrmAccount` result). The owner port returns `None` when the
/// account is not visible in the actor's Sales scope. The TypeScript
/// read always projects `branch_id: null, department_id: null` into
/// the returned scope, so they are not carried here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrmAccountFacts {
    pub company_id: String,
    pub version: i64,
}

/// CRM opportunity row projected to the facts the branch reads
/// (TypeScript `readCrmOpportunity` result, via the lead the
/// opportunity hangs from). `owner_eligible` is the raw counter the
/// owner read computes (1 when the owner is a currently eligible
/// salesperson in scope, else 0); the TypeScript write rule is
/// `Number(owner_eligible)` truthiness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrmOpportunityFacts {
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub owner_id: String,
    pub owner_eligible: i64,
    pub version: i64,
}

/// Files target scope returned on allow (TypeScript
/// `AttachmentTargetScope`). Account scopes always carry
/// `branch_id: None, department_id: None`; opportunity scopes carry
/// the lead's branch/department exactly as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrmScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub editable: bool,
}

/// The permission both CRM branches require (TypeScript
/// `operation === "read" ? "commerce.read" : "commerce.sales"`).
/// Purpose-independent: `brief` / `rfp` / `correspondence` follow the
/// same selection on both targets.
pub fn crm_required_permission(read: bool) -> &'static str {
    if read {
        "commerce.read"
    } else {
        "commerce.sales"
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn account_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current Sales assignment cannot access files for this CRM account.",
    )
}

fn opportunity_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current Sales assignment cannot access files for this opportunity.",
    )
}

/// Permission pre-check, in TypeScript order: both CRM branches deny
/// before the owner read is touched. The authorize fn runs this first
/// so a denied actor never reaches the owner facts port.
pub fn crm_permission_precheck(
    actor: &CrmActor,
    operation: Operation,
    kind: CrmTargetKind,
) -> Result<(), BusinessError> {
    if actor.has_permission(&crm_required_permission(operation.is_read())) {
        return Ok(());
    }
    Err(match kind {
        CrmTargetKind::CrmAccount => account_forbidden(),
        CrmTargetKind::CrmOpportunity => opportunity_forbidden(),
    })
}

/// CRM account decision, in TypeScript order: permission first (403),
/// then a missing/invisible row is 404. Sales-scope visibility itself
/// is the owner read's predicate, not re-checked here.
pub fn crm_account_scope(
    actor: &CrmActor,
    operation: Operation,
    row: Option<&CrmAccountFacts>,
) -> Result<CrmScope, BusinessError> {
    crm_permission_precheck(actor, operation, CrmTargetKind::CrmAccount)?;
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "CRM account not found in this Sales scope.",
        ));
    };
    Ok(CrmScope {
        company_id: row.company_id.clone(),
        branch_id: None,
        department_id: None,
        version: row.version,
        editable: !operation.is_read(),
    })
}

/// CRM opportunity decision, in TypeScript order: permission first
/// (403), then a missing/invisible row is 404, then writes require
/// the actor to be the row's currently eligible owner
/// (`ATTACHMENT_CRM_OWNER_REQUIRED`). Reads by any permitted actor in
/// scope are allowed regardless of ownership.
pub fn crm_opportunity_scope(
    actor: &CrmActor,
    operation: Operation,
    row: Option<&CrmOpportunityFacts>,
) -> Result<CrmScope, BusinessError> {
    crm_permission_precheck(actor, operation, CrmTargetKind::CrmOpportunity)?;
    let Some(row) = row else {
        return Err(err(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "Opportunity not found in this Sales scope.",
        ));
    };
    if !operation.is_read() && (row.owner_id != actor.user_id || row.owner_eligible <= 0) {
        return Err(err(
            FailureKind::Forbidden,
            "ATTACHMENT_CRM_OWNER_REQUIRED",
            "Only the current eligible salesperson can manage opportunity files.",
        ));
    }
    Ok(CrmScope {
        company_id: row.company_id.clone(),
        branch_id: Some(row.branch_id.clone()),
        department_id: row.department_id.clone(),
        version: row.version,
        editable: !operation.is_read(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> CrmActor {
        CrmActor {
            user_id: "sales-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn account(version: i64) -> CrmAccountFacts {
        CrmAccountFacts {
            company_id: "company".into(),
            version,
        }
    }

    fn opportunity(owner: &str, eligible: i64) -> CrmOpportunityFacts {
        CrmOpportunityFacts {
            company_id: "company".into(),
            branch_id: "branch-1".into(),
            department_id: Some("dept-1".into()),
            owner_id: owner.into(),
            owner_eligible: eligible,
            version: 4,
        }
    }

    #[test]
    fn operation_wire_spellings_match_typescript() {
        assert_eq!(Operation::from_wire("read"), Some(Operation::Read));
        assert_eq!(Operation::from_wire("bind"), Some(Operation::Bind));
        assert_eq!(
            Operation::from_wire("revoke-history"),
            Some(Operation::RevokeHistory)
        );
        assert_eq!(Operation::from_wire("delete"), None);
        assert!(Operation::Read.is_read());
        assert!(!Operation::Bind.is_read());
    }

    #[test]
    fn only_the_two_crm_target_types_route_here() {
        assert_eq!(target_kind("crm_account"), Some(CrmTargetKind::CrmAccount));
        assert_eq!(
            target_kind("crm_opportunity"),
            Some(CrmTargetKind::CrmOpportunity)
        );
        assert_eq!(CrmTargetKind::CrmAccount.target_type(), "crm_account");
        assert_eq!(
            CrmTargetKind::CrmOpportunity.target_type(),
            "crm_opportunity"
        );
        // Marketing targets are a different family and must fall
        // through, never widen here.
        assert_eq!(target_kind("marketing_campaign"), None);
        assert_eq!(target_kind("marketing_asset"), None);
    }

    #[test]
    fn required_permission_selects_by_operation_only() {
        assert_eq!(crm_required_permission(true), "commerce.read");
        assert_eq!(crm_required_permission(false), "commerce.sales");
    }

    #[test]
    fn account_permission_is_checked_before_the_row() {
        // No permission and no row: the TypeScript 403 wins over 404.
        let error = crm_account_scope(&actor(&[]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Your current Sales assignment cannot access files for this CRM account."
        );
        // The read grant does not satisfy a write.
        let error = crm_account_scope(
            &actor(&["commerce.read"]),
            Operation::Write,
            Some(&account(1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
    }

    #[test]
    fn account_missing_row_is_not_found_and_allow_carries_exact_scope() {
        let error =
            crm_account_scope(&actor(&["commerce.read"]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "CRM account not found in this Sales scope.");

        let scope = crm_account_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&account(7)),
        )
        .unwrap();
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id, None);
        assert_eq!(scope.department_id, None);
        assert_eq!(scope.version, 7);
        assert!(!scope.editable);

        let scope = crm_account_scope(
            &actor(&["commerce.sales"]),
            Operation::Bind,
            Some(&account(8)),
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 8);
    }

    #[test]
    fn opportunity_permission_is_checked_before_the_row() {
        let error =
            crm_opportunity_scope(&actor(&["commerce.sales"]), Operation::Read, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            error.message,
            "Your current Sales assignment cannot access files for this opportunity."
        );
    }

    #[test]
    fn opportunity_missing_row_is_not_found() {
        let error = crm_opportunity_scope(&actor(&["commerce.read"]), Operation::Read, None)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.message, "Opportunity not found in this Sales scope.");
    }

    #[test]
    fn opportunity_read_allows_any_permitted_actor_in_scope() {
        // Not the owner and not eligible: reads still allow, carrying
        // the lead's exact branch/department/version; writes deny.
        let row = opportunity("other-seller", 0);
        let scope = crm_opportunity_scope(&actor(&["commerce.read"]), Operation::Read, Some(&row))
            .unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.department_id.as_deref(), Some("dept-1"));
        assert_eq!(scope.version, 4);
        assert!(!scope.editable);
    }

    #[test]
    fn opportunity_write_requires_current_eligible_owner() {
        // The owner-eligible counter alone does not grant bystanders.
        let error = crm_opportunity_scope(
            &actor(&["commerce.sales"]),
            Operation::Write,
            Some(&opportunity("other-seller", 1)),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "ATTACHMENT_CRM_OWNER_REQUIRED");
        assert_eq!(
            error.message,
            "Only the current eligible salesperson can manage opportunity files."
        );
        // The current owner without eligibility cannot write either.
        assert!(
            crm_opportunity_scope(
                &actor(&["commerce.sales"]),
                Operation::Publish,
                Some(&opportunity("sales-1", 0)),
            )
            .is_err()
        );
        // The current eligible owner writes; version is exact.
        let scope = crm_opportunity_scope(
            &actor(&["commerce.sales"]),
            Operation::Write,
            Some(&opportunity("sales-1", 1)),
        )
        .unwrap();
        assert!(scope.editable);
        assert_eq!(scope.version, 4);
    }

    #[test]
    fn version_is_carried_exactly() {
        // The Rust scope carries the exact bigint; the JavaScript
        // `Number(row.version)` rounding above 2^53-1 is deliberately
        // not reproduced, exactly as in the Quality branch.
        let scope = crm_account_scope(
            &actor(&["commerce.read"]),
            Operation::Read,
            Some(&account(i64::MAX)),
        )
        .unwrap();
        assert_eq!(scope.version, i64::MAX);
    }

    #[test]
    fn permission_precheck_matches_scope_decisions() {
        assert!(
            crm_permission_precheck(&actor(&["commerce.read"]), Operation::Read, CrmTargetKind::CrmAccount)
                .is_ok()
        );
        assert!(
            crm_permission_precheck(
                &actor(&["commerce.read"]),
                Operation::Bind,
                CrmTargetKind::CrmOpportunity
            )
            .is_err()
        );
    }
}
