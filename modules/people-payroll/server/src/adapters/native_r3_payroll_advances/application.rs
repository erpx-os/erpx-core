//! Ports and orchestration for the payroll advance writes
//! (`requestPayrollAdvance`, `decidePayrollAdvance`). Owner Pg
//! reads and one-transaction staged commits live in `postgres`;
//! the collaboration notification binding (`stagePayrollAdvance-
//! Notification` + `payrollDecisionNotificationEffects`) stays a
//! composition port returning staged statements.

use super::domain::{
    AdvanceActor, AdvanceRow, DecisionInput, DecisionResult, EngagementRow, OP_REQUEST, Repayment,
    RequestInput, RequestResult, Stmt, decide_operation, decimal_to_minor, decision_event_json,
    decision_input_json, repayment_plan, request_event_json, request_hash, request_input_json,
    require_permission,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub type AdvanceFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool.
pub trait AdvanceReads: Send + Sync {
    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> AdvanceFuture<'a, Option<EngagementRow>>;
    fn advance_row<'a>(
        &'a self,
        company_id: &'a str,
        advance_id: &'a str,
    ) -> AdvanceFuture<'a, Option<AdvanceRow>>;
}

pub struct DecisionNotice<'a> {
    pub actor: &'a AdvanceActor,
    pub notice_id: &'a str,
    pub company_id: &'a str,
    pub requested_by: &'a str,
    pub advance_id: &'a str,
    pub version: i64,
    pub approved: bool,
    pub now_ms: i64,
}

/// Collaboration notification port: stages the advance request /
/// decision notice statements for the commit transaction.
pub trait AdvanceNoticePort: Send + Sync {
    fn request_notice<'a>(
        &'a self,
        actor: &'a AdvanceActor,
        advance_id: &'a str,
        now_ms: i64,
    ) -> AdvanceFuture<'a, Vec<Stmt>>;
    fn decision_notice<'a>(
        &'a self,
        notice: &'a DecisionNotice<'a>,
    ) -> AdvanceFuture<'a, Vec<Stmt>>;
}

fn port_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_ADVANCE_PORT_UNAVAILABLE",
        "The native payroll advance notification binding is unavailable.",
    )
}

/// Fail-closed notice port for compositions that do not bind the
/// collaboration owner yet.
pub struct FailClosedAdvanceNotice;

impl AdvanceNoticePort for FailClosedAdvanceNotice {
    fn request_notice<'a>(
        &'a self,
        _a: &'a AdvanceActor,
        _id: &'a str,
        _n: i64,
    ) -> AdvanceFuture<'a, Vec<Stmt>> {
        Box::pin(async move { Err(port_unavailable()) })
    }
    fn decision_notice<'a>(
        &'a self,
        _n: &'a DecisionNotice<'a>,
    ) -> AdvanceFuture<'a, Vec<Stmt>> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

pub struct RequestCommit<'a> {
    pub actor: &'a AdvanceActor,
    pub engagement: &'a EngagementRow,
    pub input: &'a RequestInput,
    pub amount_minor: i64,
    pub notice: &'a [Stmt],
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct DecisionCommit<'a> {
    pub actor: &'a AdvanceActor,
    pub advance_id: &'a str,
    pub input: &'a DecisionInput,
    pub row: &'a AdvanceRow,
    pub repayments: &'a [Repayment],
    pub notice: &'a [Stmt],
    pub key: &'a str,
    pub now_ms: i64,
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgAdvances`.
pub trait AdvanceUnit: Send + Sync {
    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> AdvanceFuture<'a, Option<RequestResult>>;
    fn replay_decide<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> AdvanceFuture<'a, Option<DecisionResult>>;
    fn commit_request<'a>(
        &'a self,
        commit: &'a RequestCommit<'a>,
    ) -> AdvanceFuture<'a, RequestResult>;
    fn commit_decide<'a>(
        &'a self,
        commit: &'a DecisionCommit<'a>,
    ) -> AdvanceFuture<'a, DecisionResult>;
}

pub struct AdvancePorts {
    pub reads: Arc<dyn AdvanceReads>,
    pub notice: Arc<dyn AdvanceNoticePort>,
    pub unit: Arc<dyn AdvanceUnit>,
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

/// Retained request-event evidence (stmt 23 bind).
pub fn request_evidence(input: &RequestInput, amount_minor: i64) -> String {
    request_event_json(input, amount_minor)
}

/// Retained decision-event evidence (stmt 25 bind).
pub fn decision_evidence(reason: &str, status: &str) -> String {
    decision_event_json(reason, status)
}

/// Retained order: replay, engagement read, owner/payroll gate,
/// active/pay-group/currency/amount gates, notice, staged commit.
pub async fn request_advance(
    ports: &AdvancePorts,
    actor: &AdvanceActor,
    input: &RequestInput,
    key: &str,
    now_ms: i64,
) -> Result<RequestResult, BusinessError> {
    let id = format!("payroll-advance-{key}");
    let hash = request_hash(actor, OP_REQUEST, &id, &request_input_json(input));
    if let Some(prior) = ports.unit.replay_request(key, &hash).await? {
        return Ok(prior);
    }
    let engagement = ports
        .reads
        .engagement(&actor.company_id, &input.engagement_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "ENGAGEMENT_NOT_FOUND",
                "Employee engagement not found in this Company.",
            )
        })?;
    let payroll_owner = actor.has("payroll.prepare");
    let own_request = actor.has("self.requests")
        && engagement
            .user_id
            .as_deref()
            .is_some_and(|user_id| actor.same_person(user_id));
    if !payroll_owner && !own_request {
        return Err(err(
            FailureKind::Forbidden,
            "PAYROLL_ADVANCE_REQUEST_FORBIDDEN",
            "Request your own advance or use an authorized Payroll preparation role.",
        ));
    }
    if !matches!(engagement.status.as_str(), "active" | "suspended") {
        return Err(err(
            FailureKind::Conflict,
            "ENGAGEMENT_NOT_ACTIVE",
            "Only an active employee can request a payroll advance.",
        ));
    }
    if engagement.pay_group_id.is_none() {
        return Err(err(
            FailureKind::Conflict,
            "PAY_GROUP_REQUIRED",
            "Assign a pay group before requesting an advance.",
        ));
    }
    if input.currency != engagement.currency {
        return Err(err(
            FailureKind::InvalidInput,
            "CURRENCY_MISMATCH",
            "Advance currency must match the engagement payroll currency.",
        ));
    }
    let amount_minor = decimal_to_minor(&input.amount).ok_or_else(|| {
        err(
            FailureKind::InvalidInput,
            "INVALID_ADVANCE_AMOUNT",
            "Enter a valid advance amount.",
        )
    })?;
    if amount_minor <= 0 {
        return Err(err(
            FailureKind::InvalidInput,
            "INVALID_ADVANCE_AMOUNT",
            "Advance amount must be greater than zero.",
        ));
    }
    let notice = ports.notice.request_notice(actor, &id, now_ms).await?;
    ports
        .unit
        .commit_request(&RequestCommit {
            actor,
            engagement: &engagement,
            input,
            amount_minor,
            notice: &notice,
            key,
            now_ms,
        })
        .await
}

/// Retained order: permission-by-action, replay, row/version
/// gates, cancel-owner + self-review gates, notice, staged
/// commit (repayments on approve).
pub async fn decide_advance(
    ports: &AdvancePorts,
    actor: &AdvanceActor,
    advance_id: &str,
    input: &DecisionInput,
    key: &str,
    now_ms: i64,
) -> Result<DecisionResult, BusinessError> {
    if input.action != "cancel" {
        require_permission(actor, "payroll.approve")?;
    } else if !actor.has("self.requests") && !actor.has("payroll.prepare") {
        return Err(err(
            FailureKind::Forbidden,
            "PAYROLL_ADVANCE_CANCEL_FORBIDDEN",
            "Only the requester or Payroll owner can cancel this advance.",
        ));
    }
    let operation = decide_operation(&input.action);
    let hash = request_hash(actor, &operation, advance_id, &decision_input_json(input));
    if let Some(prior) = ports.unit.replay_decide(key, &hash).await? {
        return Ok(prior);
    }
    let row = ports
        .reads
        .advance_row(&actor.company_id, advance_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "PAYROLL_ADVANCE_NOT_FOUND",
                "Payroll advance not found.",
            )
        })?;
    if row.status != "pending" || row.version != input.expected_version {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_ADVANCE_CHANGED",
            "This advance changed. Reload before deciding.",
        ));
    }
    if input.action == "cancel"
        && !actor.same_person(&row.requested_by)
        && !actor.has("payroll.prepare")
    {
        return Err(err(
            FailureKind::Forbidden,
            "PAYROLL_ADVANCE_OWNER_REQUIRED",
            "Only the requester or Payroll owner can cancel this advance.",
        ));
    }
    if input.action != "cancel" && actor.same_person(&row.requested_by) {
        return Err(err(
            FailureKind::Conflict,
            "SELF_REVIEW_FORBIDDEN",
            "A different person must decide the payroll advance.",
        ));
    }
    let notice_id = format!("payroll-advance-result-{key}");
    let notice = ports
        .notice
        .decision_notice(&DecisionNotice {
            actor,
            notice_id: &notice_id,
            company_id: &actor.company_id,
            requested_by: &row.requested_by,
            advance_id,
            version: input.expected_version + 1,
            approved: input.action == "approve",
            now_ms,
        })
        .await?;
    let repayments = if input.action == "approve" {
        repayment_plan(&row)
    } else {
        Vec::new()
    };
    ports
        .unit
        .commit_decide(&DecisionCommit {
            actor,
            advance_id,
            input,
            row: &row,
            repayments: &repayments,
            notice: &notice,
            key,
            now_ms,
        })
        .await
}
