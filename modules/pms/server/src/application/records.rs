//! Native PMS stock-record and lost-property orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable
//! unit. Current Account/assignment authority is supplied by
//! composition; this use case never mints an actor, Company,
//! permission or staff label. Stock effects travel on the plan/outbox
//! payload to the composition stock port.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::records::{
    invalid, plan_records, PmsRecordsActor, PmsRecordsCommand, PmsRecordsFacts, PmsRecordsInput,
    PmsRecordsPlan, PmsRecordsResult,
};
use crate::domain::room_board::{not_found, record_not_found};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsRecordsRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, Option<PmsRecordsResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, PmsRecordsFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and
    /// outbox together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsRecordsPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsRecordsResult, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained stock-record / lost-property command as one
/// idempotent owner command.
pub async fn pms_records<R>(
    actor: &PmsRecordsActor,
    key: &CommandKey,
    command: &PmsRecordsCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsRecordsResult, R::Error>
where
    R: PmsRecordsRepository,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    let request_hash = records_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, key, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    let needs_item = matches!(normalized.input, PmsRecordsInput::Movement(_));
    if needs_item && facts.item.is_none() {
        return Err(record_not_found().into());
    }
    let names_lost = match &normalized.input {
        PmsRecordsInput::LostSave(input) => input.id.is_some(),
        PmsRecordsInput::LostRelease(_) => true,
        PmsRecordsInput::Movement(_) => false,
    };
    if names_lost && facts.lost.is_none() {
        return Err(record_not_found().into());
    }
    let plan = plan_records(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the
/// same actor, Company/branch scope, operation, target property/record
/// and bounded input as the retained receipt.
pub fn records_request_hash(
    actor: &PmsRecordsActor,
    command: &PmsRecordsCommand,
) -> Result<String, BusinessError> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Fingerprint<'a> {
        actor: &'a str,
        assignment: &'a str,
        role: &'a str,
        revision: i64,
        assignment_version: i64,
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
        #[serde(rename = "movement")]
        Movement {
            item_id: &'a str,
            quantity: i64,
            room_id: &'a str,
            guest_account_id: &'a str,
            reason: &'a str,
        },
        #[serde(rename = "lost.save")]
        LostSave {
            id: Option<&'a str>,
            description: &'a str,
            room_id: &'a str,
            guest_id: &'a str,
            location: &'a str,
            notes: &'a str,
            found_date: &'a str,
        },
        #[serde(rename = "lost.release")]
        LostRelease {
            id: &'a str,
            state: &'a str,
            notes: &'a str,
        },
    }
    let (input, record_id) = match &command.input {
        PmsRecordsInput::Movement(input) => (
            Input::Movement {
                item_id: &input.item_id,
                quantity: input.quantity,
                room_id: &input.room_id,
                guest_account_id: &input.guest_account_id,
                reason: &input.reason,
            },
            input.item_id.as_str(),
        ),
        PmsRecordsInput::LostSave(input) => (
            Input::LostSave {
                id: input.id.as_deref(),
                description: &input.description,
                room_id: &input.room_id,
                guest_id: &input.guest_id,
                location: &input.location,
                notes: &input.notes,
                found_date: &input.found_date,
            },
            input.id.as_deref().unwrap_or(&input.room_id),
        ),
        PmsRecordsInput::LostRelease(input) => (
            Input::LostRelease {
                id: &input.id,
                state: input.state.as_str(),
                notes: &input.notes,
            },
            input.id.as_str(),
        ),
    };
    let value = Fingerprint {
        actor: &actor.board.user_id,
        assignment: &actor.assignment_id,
        role: &actor.role,
        revision: actor.revision,
        assignment_version: actor.assignment_version,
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
