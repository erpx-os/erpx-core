//! Bind a registered Marketing read plan on the caller's own transaction.
//!
//! The adapter only maps caller scope facts onto the exact registered SQL and
//! its ordered bind positions. It never opens a connection, commits, locks, or
//! changes a live TypeScript reader; authority stays with the retained caller.
use crate::public::native_read::{self, BindField, ReadPlan};
use erpx_platform_shared_server::public::BusinessError;

/// Scope facts the live caller already resolved from its WorkContext.
#[derive(Clone, Debug, Default)]
pub struct ReadScope<'a> {
    /// Public Marketing asset identifier (not a typed `RecordId`).
    pub asset_id: Option<&'a str>,
    pub company_id: Option<&'a str>,
    /// Active-form / form-content version, bound as a PG integer.
    pub version: Option<i64>,
    /// Public Marketing campaign identifier.
    pub campaign_id: Option<&'a str>,
    /// Purchase command identity and authority facts on the shared ledger.
    pub command_id: Option<&'a str>,
    pub operation: Option<&'a str>,
    pub record_id: Option<&'a str>,
    pub actor_id: Option<&'a str>,
    /// Public form submission key for the receipt image snapshot.
    pub submission_key: Option<&'a str>,
    /// Assignment id for the selected Marketing module probe.
    pub assignment_id: Option<&'a str>,
    /// Current actor facts used by the retired assignment-scope guards.
    pub user_id: Option<&'a str>,
    pub role: Option<&'a str>,
    /// Nullable scope node; absent binds SQL `NULL`.
    pub branch_id: Option<&'a str>,
    /// Nullable scope node; absent binds SQL `NULL`.
    pub department_id: Option<&'a str>,
    /// Purchased-work candidate ids as a JSON text array; non-empty by caller guard.
    pub work_ids: Option<&'a str>,
    /// Executive engagement range lower bound, epoch milliseconds.
    pub from_ms: Option<i64>,
    /// Executive engagement range upper bound (exclusive), epoch milliseconds.
    pub to_ms: Option<i64>,
    pub now_ms: Option<i64>,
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
        BindField::AssetId => "The Marketing read needs the asset id.",
        BindField::CompanyId => "The Marketing read needs the current Company.",
        BindField::Version => "The Marketing read needs the active form version.",
        BindField::CampaignId => "The Marketing read needs the campaign id.",
        BindField::CommandId => "The Marketing read needs the command id.",
        BindField::Operation => "The Marketing read needs the command operation.",
        BindField::RecordId => "The Marketing read needs the command record id.",
        BindField::ActorId => "The Marketing read needs the command actor id.",
        BindField::SubmissionKey => "The Marketing read needs the form submission key.",
        BindField::AssignmentId => "The Marketing read needs the assignment id.",
        BindField::UserId => "The Marketing read needs the current user.",
        BindField::Role => "The Marketing read needs the current role.",
        BindField::WorkIds => "The Marketing read needs the work ids.",
        BindField::FromMs => "The Marketing read needs the range lower bound.",
        BindField::ToMs => "The Marketing read needs the range upper bound.",
        BindField::NowMs => "The Marketing read needs the current time.",
        BindField::BranchId | BindField::DepartmentId => unreachable!("nullable scope node"),
    };
    BusinessError::invalid("MARKETING_READ_SCOPE_REQUIRED", message)
}

pub(crate) fn bind_fields(
    fields: &[BindField],
    scope: &ReadScope<'_>,
) -> Result<Vec<Option<String>>, BusinessError> {
    let mut binds = Vec::with_capacity(fields.len());
    for &field in fields {
        let required = |value: Option<&str>| {
            value
                .map(str::to_owned)
                .ok_or_else(|| scope_required(field))
        };
        let value = match field {
            // Nullable scope nodes bind SQL `NULL` when the caller has no node.
            BindField::BranchId => scope.branch_id.map(str::to_owned),
            BindField::DepartmentId => scope.department_id.map(str::to_owned),
            BindField::AssetId => Some(required(scope.asset_id)?),
            BindField::CompanyId => Some(required(scope.company_id)?),
            BindField::Version => Some(
                scope
                    .version
                    .map(|version| version.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
            BindField::CampaignId => Some(required(scope.campaign_id)?),
            BindField::CommandId => Some(required(scope.command_id)?),
            BindField::Operation => Some(required(scope.operation)?),
            BindField::RecordId => Some(required(scope.record_id)?),
            BindField::ActorId => Some(required(scope.actor_id)?),
            BindField::SubmissionKey => Some(required(scope.submission_key)?),
            BindField::AssignmentId => Some(required(scope.assignment_id)?),
            BindField::UserId => Some(required(scope.user_id)?),
            BindField::Role => Some(required(scope.role)?),
            BindField::WorkIds => Some(required(scope.work_ids)?),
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
            BindField::NowMs => Some(
                scope
                    .now_ms
                    .map(|value| value.to_string())
                    .ok_or_else(|| scope_required(field))?,
            ),
        };
        binds.push(value);
    }
    Ok(binds)
}

/// Bind `kind` using `scope`, preserving the exact registered SQL and order.
pub fn bind(kind: &str, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let plan: &'static ReadPlan = native_read::plan(kind).ok_or_else(native_read::invalid)?;
    Ok(BoundPlan {
        kind: plan.kind,
        sql: plan.sql,
        binds: bind_fields(plan.binds, scope)?,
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
            version: Some(3),
            campaign_id: Some("campaign-1"),
            command_id: Some("command-1"),
            operation: Some("marketing.asset.activate"),
            record_id: Some("record-1"),
            actor_id: Some("actor-1"),
            submission_key: Some("submission-1"),
            assignment_id: Some("assignment-1"),
            user_id: Some("user-1"),
            role: Some("owner"),
            branch_id: None,
            department_id: Some("department-1"),
            work_ids: Some("[\"candidate-1\"]"),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            now_ms: Some(1_704_067_200_000),
        }
    }

    #[test]
    fn every_registered_kind_binds_without_losing_its_plan() {
        for kind in kinds::kinds() {
            let bound = bind(kind, &full_scope()).expect("bindable plan");
            let plan = kinds::plan(kind).unwrap();
            assert_eq!(bound.kind, kind);
            assert_eq!(bound.sql, plan.sql);
            assert_eq!(bound.binds.len(), bound.sql.matches('?').count(), "{kind}");
        }
    }

    #[test]
    fn form_binds_preserve_asset_company_version_order() {
        let bound = bind(kinds::RD_FORM_CONTENT_ROW, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("asset-1".to_owned()),
                Some("company-1".to_owned()),
                Some("3".to_owned())
            ]
        );
        let public = bind(kinds::RD_FORM_PUBLIC, &full_scope()).unwrap();
        assert_eq!(public.binds, vec![Some("asset-1".to_owned())]);
        let campaign = bind(kinds::RD_CAMPAIGN_EXISTS, &full_scope()).unwrap();
        assert_eq!(
            campaign.binds,
            vec![
                Some("campaign-1".to_owned()),
                Some("company-1".to_owned())
            ]
        );
    }

    #[test]
    fn public_submission_receipt_witness_binds_key_company_form_and_version_in_order() {
        let bound = bind(kinds::RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("submission-1".to_owned()),
                Some("company-1".to_owned()),
                Some("asset-1".to_owned()),
                Some("3".to_owned())
            ]
        );
        assert_eq!(bound.binds.len(), bound.sql.matches('?').count());
        // Full byte equality with the frozen TS oracle (`publicSubmissionReceiptWitness`).
        assert_eq!(
            bound.sql,
            concat!(
                "SELECT 1 FROM marketing_public_receipts receipt JOIN (",
                "SELECT candidate.* FROM marketing_lead_candidates candidate\n",
                " JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n",
                " JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n",
                " JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n",
                " WHERE length(trim(candidate.consent_evidence))>=3",
                ") candidate ON candidate.id=receipt.candidate_id WHERE receipt.key=? AND candidate.company_id=? AND candidate.form_id=? AND candidate.form_version=?"
            )
        );
    }

    #[test]
    fn receipt_guard_binds_command_operation_record_actor_company_in_order() {
        let bound = bind(kinds::RD_COMMAND_RECEIPT_PRIOR, &full_scope()).unwrap();
        assert_eq!(
            bound.binds,
            vec![
                Some("command-1".to_owned()),
                Some("marketing.asset.activate".to_owned()),
                Some("record-1".to_owned()),
                Some("actor-1".to_owned()),
                Some("company-1".to_owned()),
            ]
        );
        assert_eq!(bound.binds.len(), bound.sql.matches('?').count());
    }

    #[test]
    fn executive_metric_binds_preserve_purchased_scope_and_range_order() {
        let candidate = bind(kinds::RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH, &full_scope()).unwrap();
        assert_eq!(
            candidate.binds,
            vec![
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("owner".to_owned()),
                Some("assignment-1".to_owned()),
                Some("company-1".to_owned()),
                None,
                None,
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
            ]
        );
        let engagement = bind(kinds::RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH, &full_scope()).unwrap();
        assert_eq!(
            engagement.binds,
            vec![
                Some("company-1".to_owned()),
                None,
                None,
                Some("department-1".to_owned()),
                Some("department-1".to_owned()),
                Some("1704067200000".to_owned()),
                Some("1735689600000".to_owned()),
            ]
        );
        let enforced = bind(kinds::RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS, &full_scope()).unwrap();
        assert_eq!(enforced.binds.len(), 11);
        assert_eq!(enforced.binds[9], Some("1704067200000".to_owned()));
        assert_eq!(enforced.binds[10], Some("1735689600000".to_owned()));
        let missing = ReadScope {
            from_ms: None,
            ..full_scope()
        };
        assert_eq!(
            bind(kinds::RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH, &missing)
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn required_scope_and_unknown_kind_are_validation_errors() {
        assert_eq!(
            bind("bogus.read", &full_scope()).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
        assert_eq!(
            bind(kinds::RD_ASSET_POINT, &ReadScope::default())
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_FORM_SOURCE, &ReadScope::default())
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_CAMPAIGN_EXISTS, &ReadScope::default())
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
    }
}
