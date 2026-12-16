//! Native PMS stay-lifecycle command orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable unit.
//! Commercial package entitlement and current Account/assignment authority are
//! public ports supplied by composition; this use case never mints an actor,
//! Company, permission or staff label.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::room_board::record_not_found;
use crate::domain::stay_lifecycle::{
    PmsStayLifecycleActor, PmsStayLifecycleCommand, PmsStayLifecycleFacts, PmsStayLifecycleInput,
    PmsStayLifecyclePlan, PmsStayLifecycleResult, invalid, plan_stay_lifecycle,
};
use crate::domain::stay_room::PmsStayRoomEntitlement;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use sha2::{Digest, Sha256};

pub trait PmsStayLifecycleRepository: Send {
    type Error: From<BusinessError> + Send;
    /// Replay one committed receipt for this exact command key. A mismatched
    /// request hash is an idempotency conflict, never a second write.
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsStayLifecycleCommand,
    ) -> PmsBoardFuture<'a, Option<PmsStayLifecycleResult>, Self::Error>;
    /// Lock the property row and load every owner fact this command needs.
    fn load<'a>(
        &'a mut self,
        actor: &'a PmsStayLifecycleActor,
        command: &'a PmsStayLifecycleCommand,
    ) -> PmsBoardFuture<'a, PmsStayLifecycleFacts, Self::Error>;
    /// Persist the planned rows, property version, receipt, audit and outbox
    /// together in the caller's serializable transaction.
    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsStayLifecycleActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsStayLifecyclePlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsStayLifecycleResult, Self::Error>;
}

/// Commercial public `pms.front-desk` settlement boundary (shared with the
/// stay-room family).
pub trait PmsStayLifecycleEntitlementPort {
    type Error: Send;
    fn entitlement<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsStayRoomEntitlement, Self::Error>;
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "The retained result is unavailable.",
    )
}

/// Execute one retained stay-lifecycle command as one idempotent owner
/// command.
pub async fn pms_stay_lifecycle<R, E>(
    actor: &PmsStayLifecycleActor,
    key: &CommandKey,
    command: &PmsStayLifecycleCommand,
    repository: &mut R,
    entitlement: &mut E,
    now: i64,
) -> Result<PmsStayLifecycleResult, R::Error>
where
    R: PmsStayLifecycleRepository,
    E: PmsStayLifecycleEntitlementPort,
    R::Error: From<E::Error>,
{
    actor.require_command(command.operation(), now)?;
    let mut normalized = command.clone();
    normalized.normalize();
    normalized.validate()?;
    entitlement
        .entitlement(&actor.board.company_id)
        .await
        .map_err(R::Error::from)?
        .require_settle_existing()?;
    let request_hash = stay_lifecycle_request_hash(actor, &normalized)?;
    if let Some(result) = repository.replay(key, &request_hash, &normalized).await? {
        if result.property_id != normalized.property_id
            || result.version < 1
            || result.version != normalized.expected_version + 1
            || result.id.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(result);
    }
    let facts = repository.load(actor, &normalized).await?;
    let loaded_id = match &normalized.input {
        PmsStayLifecycleInput::ReservationNoShow(_) => facts
            .reservation
            .as_ref()
            .filter(|record| record.kind == "reservation")
            .map(|record| record.id.as_str()),
        _ => facts.stay.as_ref().map(|record| record.id.as_str()),
    };
    if loaded_id
        != normalized
            .input
            .stay_id()
            .or_else(|| match &normalized.input {
                PmsStayLifecycleInput::ReservationNoShow(input) => Some(input.id.as_str()),
                _ => None,
            })
    {
        return Err(record_not_found().into());
    }
    let plan = plan_stay_lifecycle(actor, key, &facts, &normalized, now)?;
    repository
        .commit(actor, key, &request_hash, plan, now)
        .await
}

/// Stable request fingerprint used by the command receipt. It covers the same
/// actor, Company/branch scope, operation, target property/record and bounded
/// input as the retained command receipt.
pub fn stay_lifecycle_request_hash(
    actor: &PmsStayLifecycleActor,
    command: &PmsStayLifecycleCommand,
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
        #[serde(rename = "reservation.no_show")]
        ReservationNoShow {
            id: &'a str,
            reason: &'a str,
            fee: i64,
            expected_version: Option<i64>,
        },
        #[serde(rename = "stay.cancel")]
        StayCancel {
            id: &'a str,
            reason: &'a str,
            fee: i64,
            expected_version: Option<i64>,
        },
        #[serde(rename = "stay.no_show")]
        StayNoShow {
            id: &'a str,
            reason: &'a str,
            fee: i64,
            expected_version: Option<i64>,
        },
        #[serde(rename = "stay.guest")]
        StayGuest { stay_id: &'a str, guest_id: &'a str },
        #[serde(rename = "stay.route_guest_account")]
        StayRoute {
            stay_id: &'a str,
            guest_account_id: &'a str,
        },
        #[serde(rename = "stay.check_in")]
        StayCheckIn { stay_id: &'a str },
        #[serde(rename = "stay.check_out")]
        StayCheckOut {
            stay_id: &'a str,
            late_fee: i64,
            reason: &'a str,
        },
        #[serde(rename = "stay.preview_checkout")]
        StayPreviewCheckout { stay_id: &'a str },
    }
    let input = match &command.input {
        PmsStayLifecycleInput::ReservationNoShow(input) => Input::ReservationNoShow {
            id: &input.id,
            reason: &input.reason,
            fee: input.fee,
            expected_version: input.expected_version,
        },
        PmsStayLifecycleInput::StayCancel(input) => Input::StayCancel {
            id: &input.id,
            reason: &input.reason,
            fee: input.fee,
            expected_version: input.expected_version,
        },
        PmsStayLifecycleInput::StayNoShow(input) => Input::StayNoShow {
            id: &input.id,
            reason: &input.reason,
            fee: input.fee,
            expected_version: input.expected_version,
        },
        PmsStayLifecycleInput::StayGuest(input) => Input::StayGuest {
            stay_id: &input.stay_id,
            guest_id: &input.guest_id,
        },
        PmsStayLifecycleInput::StayRouteGuestAccount(input) => Input::StayRoute {
            stay_id: &input.stay_id,
            guest_account_id: &input.guest_account_id,
        },
        PmsStayLifecycleInput::StayCheckIn(input) => Input::StayCheckIn {
            stay_id: &input.stay_id,
        },
        PmsStayLifecycleInput::StayCheckOut(input) => Input::StayCheckOut {
            stay_id: &input.stay_id,
            late_fee: input.late_fee,
            reason: &input.reason,
        },
        PmsStayLifecycleInput::StayPreviewCheckout(input) => Input::StayPreviewCheckout {
            stay_id: &input.stay_id,
        },
    };
    let record_id = match &command.input {
        PmsStayLifecycleInput::ReservationNoShow(input) => input.id.as_str(),
        PmsStayLifecycleInput::StayCancel(input) | PmsStayLifecycleInput::StayNoShow(input) => {
            input.id.as_str()
        }
        other => other.stay_id().unwrap_or(&command.property_id),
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
