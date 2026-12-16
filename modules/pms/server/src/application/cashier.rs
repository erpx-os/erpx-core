//! Native PMS cashier credit/shift orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Current Account/assignment authority and linked-person aliases
//! are supplied by composition; this use case never mints an actor,
//! Company, permission or staff label. Journal posting for `cash.move`
//! and nonzero shift variances stays with the Finance posting port and
//! travels on the plan/outbox payload.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::cashier::{
    PmsCashierActor, PmsCashierCommand, PmsCashierFacts, PmsCashierInput, PmsCashierPlan,
    PmsCashierResult, invalid, plan_cashier,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsCashierRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsCashierCommand,
    ) -> PmsBoardFuture<'a, Option<PmsCashierResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsCashierActor,
        command: &'a PmsCashierCommand,
    ) -> PmsBoardFuture<'a, PmsCashierFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsCashierActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsCashierPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsCashierResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained cashier credit/shift command as one idempotent
/// owner command.
pub async fn pms_cashier<R>(
    actor: &PmsCashierActor,
    key: &CommandKey,
    command: &PmsCashierCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsCashierResult, R::Error>
where
    R: PmsCashierRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = cashier_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
            || result.state.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    match &normalized.input {
        PmsCashierInput::CreditDecision(_) if facts.credit.is_none() => {
            return Err(record_not_found().into());
        }
        PmsCashierInput::ShiftClose(_)
        | PmsCashierInput::ShiftReview(_)
        | PmsCashierInput::CashMove(_) => {
            if facts.shift.is_none() {
                return Err(record_not_found().into());
            }
        }
        _ => {}
    }
    let plan = plan_cashier(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor, Company/branch scope, linked-person aliases, operation,
/// target property/record and bounded input as the retained receipt.
pub fn cashier_request_hash(
    actor: &PmsCashierActor,
    command: &PmsCashierCommand,
) -> Result<String, BusinessError> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Fingerprint<'a> {
        actor: &'a str,
        assignment: &'a str,
        role: &'a str,
        revision: i64,
        assignment_version: i64,
        person_ids: &'a [String],
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
        operation: &'a str,
        record_id: &'a str,
        input: Input<'a>,
    }
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase", tag = "kind")]
    enum Input<'a> {
        #[serde(rename = "credit.request")]
        CreditRequest {
            party_id: &'a str,
            limit: i64,
            terms: i64,
        },
        #[serde(rename = "credit.decision")]
        CreditDecision { credit_id: &'a str },
        #[serde(rename = "shift.open")]
        ShiftOpen { name: &'a str, opening: i64 },
        #[serde(rename = "shift.close")]
        ShiftClose {
            shift_id: &'a str,
            counted: i64,
            handover: &'a str,
        },
        #[serde(rename = "shift.review")]
        ShiftReview { shift_id: &'a str },
        #[serde(rename = "cash.move")]
        CashMove {
            shift_id: &'a str,
            amount: i64,
            reason: &'a str,
        },
    }
    let input = match &command.input {
        PmsCashierInput::CreditRequest(input) => Input::CreditRequest {
            party_id: &input.party_id,
            limit: input.limit,
            terms: input.terms,
        },
        PmsCashierInput::CreditDecision(input) => Input::CreditDecision {
            credit_id: &input.credit_id,
        },
        PmsCashierInput::ShiftOpen(input) => Input::ShiftOpen {
            name: &input.name,
            opening: input.opening,
        },
        PmsCashierInput::ShiftClose(input) => Input::ShiftClose {
            shift_id: &input.shift_id,
            counted: input.counted,
            handover: &input.handover,
        },
        PmsCashierInput::ShiftReview(input) => Input::ShiftReview {
            shift_id: &input.shift_id,
        },
        PmsCashierInput::CashMove(input) => Input::CashMove {
            shift_id: &input.shift_id,
            amount: input.amount,
            reason: &input.reason,
        },
    };
    let record_id = command.input.target_id().unwrap_or(&command.property_id);
    let value = Fingerprint {
        actor: &actor.board.user_id,
        assignment: &actor.assignment_id,
        role: &actor.role,
        revision: actor.revision,
        assignment_version: actor.assignment_version,
        person_ids: &actor.person_ids,
        company: &actor.board.company_id,
        branch: actor.board.branch_id.as_deref(),
        department: actor.board.department_id.as_deref(),
        operation: command.operation().as_str(),
        record_id,
        input,
    };
    let payload = serde_json::to_vec(&value).map_err(|_| invalid())?;
    Ok(format!("{:x}", Sha256::digest(payload)))
}
