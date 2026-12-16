//! Ports and orchestration for the account-mapping /
//! cost-assignment writes (`savePayrollAccountMapping`,
//! `verifyPayrollCostAssignment`, `approvePayrollAccountMapping`).
//! Owner Pg reads and one-transaction staged commits live in
//! `postgres`; no composition port is needed (finance chart /
//! account reads and the IAM same-person review guard execute as
//! owner-local SQL on the holding pool).

use super::domain::{
    AccountRow, ApproveResult, AssignmentRow, ChartRow, GroupRow, MappingActor, MappingRow,
    OP_APPROVE, OP_SAVE, OP_VERIFY, SaveInput, SaveResult, VerifyInput, VerifyResult,
    category_message, expected_version_json, mapped_ids, require_company_scope, require_permission,
    required_category, save_input_json, verify_input_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type MappingFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll + finance
/// payroll-owner read plans).
pub trait MappingReads: Send + Sync {
    fn active_pay_group<'a>(
        &'a self,
        company_id: &'a str,
        pay_group_id: &'a str,
    ) -> MappingFuture<'a, Option<GroupRow>>;
    fn chart_base_currency<'a>(
        &'a self,
        company_id: &'a str,
        chart_id: &'a str,
    ) -> MappingFuture<'a, Option<ChartRow>>;
    fn mapping_accounts<'a>(
        &'a self,
        company_id: &'a str,
        chart_id: &'a str,
        ids: &'a [String],
    ) -> MappingFuture<'a, Vec<AccountRow>>;
    fn mapping_row<'a>(
        &'a self,
        company_id: &'a str,
        mapping_id: &'a str,
    ) -> MappingFuture<'a, Option<MappingRow>>;
    fn cost_assignment<'a>(
        &'a self,
        company_id: &'a str,
        assignment_id: &'a str,
    ) -> MappingFuture<'a, Option<AssignmentRow>>;
    fn cost_history_exists<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> MappingFuture<'a, bool>;
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgAccountMappings`.
pub trait MappingUnit: Send + Sync {
    fn replay_save<'a>(&'a self, key: &'a str, hash: &str)
    -> MappingFuture<'a, Option<SaveResult>>;
    fn replay_verify<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> MappingFuture<'a, Option<VerifyResult>>;
    fn replay_approve<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> MappingFuture<'a, Option<ApproveResult>>;
    fn commit_save<'a>(
        &'a self,
        actor: &'a MappingActor,
        pay_group_id: &'a str,
        input: &'a SaveInput,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, SaveResult>;
    fn commit_verify<'a>(
        &'a self,
        actor: &'a MappingActor,
        assignment_id: &'a str,
        input: &'a VerifyInput,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, VerifyResult>;
    fn commit_approve<'a>(
        &'a self,
        actor: &'a MappingActor,
        mapping_id: &'a str,
        row: &'a MappingRow,
        expected_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> MappingFuture<'a, ApproveResult>;
}

pub struct MappingPorts {
    pub reads: Arc<dyn MappingReads>,
    pub unit: Arc<dyn MappingUnit>,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn key_invalid() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

/// Retained order: authorize, scope, replay, group/chart/account
/// gates, staged commit.
pub async fn save_mapping(
    ports: &MappingPorts,
    actor: &MappingActor,
    pay_group_id: &str,
    input: &SaveInput,
    key: &str,
    now_ms: i64,
) -> Result<SaveResult, BusinessError> {
    require_permission(actor, "finance.approve")?;
    require_company_scope(
        actor,
        "Use a Company finance assignment for payroll mapping.",
    )?;
    let id = format!("payroll-mapping-{key}");
    let hash = super::domain::request_hash(actor, OP_SAVE, &id, &save_input_json(input));
    if let Some(prior) = ports.unit.replay_save(key, &hash).await? {
        return Ok(prior);
    }
    let group = ports
        .reads
        .active_pay_group(&actor.company_id, pay_group_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "PAY_GROUP_NOT_FOUND",
                "Active pay group not found.",
            )
        })?;
    let chart = ports
        .reads
        .chart_base_currency(&actor.company_id, &input.chart_id)
        .await?;
    if chart.as_ref().map(|row| row.base_currency.as_str()) != Some(group.currency.as_str()) {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_CHART_CURRENCY",
            "Payroll chart must use the pay-group currency.",
        ));
    }
    let ids = mapped_ids(input);
    let accounts = ports
        .reads
        .mapping_accounts(&actor.company_id, &input.chart_id, &ids)
        .await?;
    if accounts.len() != ids.len() || accounts.iter().any(|row| row.currency != group.currency) {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_ACCOUNT_INVALID",
            "Every mapped account must be active in the selected chart and currency.",
        ));
    }
    let categories: BTreeMap<&str, &str> = accounts
        .iter()
        .map(|row| (row.id.as_str(), row.category.as_str()))
        .collect();
    for (field, value) in &input.accounts {
        if !field.ends_with("AccountId") {
            continue;
        }
        let required = required_category(field);
        if categories.get(value.as_str()) != Some(&required) {
            return Err(category_message(field, required));
        }
    }
    ports
        .unit
        .commit_save(actor, pay_group_id, input, key, now_ms)
        .await
}

/// Retained order: authorize, scope, replay, assignment/history
/// gates, staged commit.
pub async fn verify_assignment(
    ports: &MappingPorts,
    actor: &MappingActor,
    assignment_id: &str,
    input: &VerifyInput,
    key: &str,
    now_ms: i64,
) -> Result<VerifyResult, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    require_company_scope(
        actor,
        "Use a Company Payroll assignment to verify historical cost units.",
    )?;
    let hash =
        super::domain::request_hash(actor, OP_VERIFY, assignment_id, &verify_input_json(input));
    if let Some(prior) = ports.unit.replay_verify(key, &hash).await? {
        return Ok(prior);
    }
    let assignment = ports
        .reads
        .cost_assignment(&actor.company_id, assignment_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "PAYROLL_COST_ASSIGNMENT_NOT_FOUND",
                "Dated cost assignment not found.",
            )
        })?;
    if assignment.evidence_status != "legacy_unverified"
        || assignment.source != "migration"
        || assignment.version != input.expected_version
    {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_COST_ASSIGNMENT_CHANGED",
            "Only an unchanged imported interval can be verified here.",
        ));
    }
    let history = ports
        .reads
        .cost_history_exists(&actor.company_id, &assignment.engagement_id)
        .await?;
    if history
        || assignment.branch_id != assignment.current_branch_id
        || assignment.department_id != assignment.current_department_id
    {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_COST_HISTORY_RECONSTRUCTION_REQUIRED",
            "Recorded organization changes need dated reconstruction before this interval can be verified.",
        ));
    }
    ports
        .unit
        .commit_verify(actor, assignment_id, input, key, now_ms)
        .await
}

/// Retained order: authorize, scope, replay, row/version/self
/// gates, staged commit.
pub async fn approve_mapping(
    ports: &MappingPorts,
    actor: &MappingActor,
    mapping_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<ApproveResult, BusinessError> {
    require_permission(actor, "finance.approve")?;
    require_company_scope(
        actor,
        "Use a Company finance assignment for payroll mapping.",
    )?;
    let hash = super::domain::request_hash(
        actor,
        OP_APPROVE,
        mapping_id,
        &expected_version_json(expected_version),
    );
    if let Some(prior) = ports.unit.replay_approve(key, &hash).await? {
        return Ok(prior);
    }
    let row = ports
        .reads
        .mapping_row(&actor.company_id, mapping_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "PAYROLL_MAPPING_NOT_FOUND",
                "Payroll account mapping not found.",
            )
        })?;
    if row.status != "draft" || row.version != expected_version {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_MAPPING_CHANGED",
            "Refresh this mapping before approval.",
        ));
    }
    if actor.same_person(&row.created_by) {
        return Err(err(
            FailureKind::Conflict,
            "SELF_REVIEW_FORBIDDEN",
            "A different Finance approver must approve the mapping.",
        ));
    }
    ports
        .unit
        .commit_approve(actor, mapping_id, &row, expected_version, key, now_ms)
        .await
}
