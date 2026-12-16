//! Native PMS staff-receipt cashier orchestration.
//!
//! The repository owns only PMS rows under the caller's serializable unit.
//! Current Account/assignment authority is a public port supplied by
//! composition; this use case never mints an actor, Company, permission or
//! staff label. Finance journal posting and receipt-document issuance are
//! returned as declarative effects for the composition poster (the retained
//! `effects()` tail), never written by this owner port.
use crate::application::room_board::PmsBoardFuture;
use crate::domain::cashier::{
    invalid, plan_cashier, PmsCashierActor, PmsCashierCommand, PmsCashierDocument,
    PmsCashierEffects, PmsCashierFacts, PmsCashierPlan, PmsCashierPosting, PmsCashierResult,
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
    /// Persist the planned rows, property version, receipt, audit and outbox
    /// together in the caller's serializable transaction.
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

/// Property facts the composition poster needs (mirrors `PmsRefundProperty`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsCashierProperty {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub business_date: String,
    pub config_json: String,
}

impl From<&crate::domain::room_board::PmsPropertyRow> for PmsCashierProperty {
    fn from(property: &crate::domain::room_board::PmsPropertyRow) -> Self {
        Self {
            id: property.id.clone(),
            company_id: property.company_id.clone(),
            branch_id: property.branch_id.clone(),
            business_date: property.business_date.clone(),
            config_json: property.config_json.clone(),
        }
    }
}

/// Finance effects the caller must post after the repository commit.
#[derive(Clone, Debug, Default)]
pub struct PmsCashierEffectsOut {
    pub postings: Vec<PmsCashierPosting>,
    pub documents: Vec<PmsCashierDocument>,
}

impl From<PmsCashierEffects> for PmsCashierEffectsOut {
    fn from(effects: PmsCashierEffects) -> Self {
        Self {
            postings: effects.postings,
            documents: effects.documents,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PmsCashierOutcome {
    pub result: PmsCashierResult,
    /// `None` on idempotent replay: nothing was written, nothing posts.
    pub property: Option<PmsCashierProperty>,
    pub effects: PmsCashierEffectsOut,
}

/// Execute one retained staff-receipt command as one idempotent owner
/// command. Returns the receipt plus its declarative Finance effects;
/// composition posts them on the same connection before commit.
pub async fn pms_cashier<R>(
    actor: &PmsCashierActor,
    key: &CommandKey,
    command: &PmsCashierCommand,
    repository: &mut R,
    now: i64,
) -> Result<PmsCashierOutcome, R::Error>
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
            || result.account_id.is_empty()
        {
            return Err(idempotency_conflict().into());
        }
        return Ok(PmsCashierOutcome {
            result,
            property: None,
            effects: PmsCashierEffectsOut::default(),
        });
    }
    let facts = repository.load(actor, &normalized).await?;
    if facts.property.id != normalized.property_id
        || facts.property.company_id != actor.board.company_id
    {
        return Err(not_found().into());
    }
    if facts.account.is_none() || facts.shift.is_none() {
        return Err(record_not_found().into());
    }
    let plan = plan_cashier(actor, key, &facts, &normalized, now)?;
    let property = PmsCashierProperty::from(&facts.property);
    let effects = PmsCashierEffectsOut::from(plan.effects.clone());
    let result = repository
        .commit(actor, key, &request_hash, plan, now)
        .await?;
    Ok(PmsCashierOutcome {
        result,
        property: Some(property),
        effects,
    })
}

/// Stable request fingerprint used by the command receipt. It covers the same
/// actor, Company/branch scope, operation, target property/account and
/// bounded input as the retained command receipt.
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
        #[serde(rename = "payment.receive")]
        Receive {
            guest_account_id: &'a str,
            amount: i64,
            method: &'a str,
            reference: &'a str,
            shift_id: &'a str,
        },
        #[serde(rename = "payment.deposit")]
        Deposit {
            guest_account_id: &'a str,
            amount: i64,
            method: &'a str,
            reference: &'a str,
            shift_id: &'a str,
        },
    }
    let input = match command.operation {
        crate::domain::cashier::PmsCashierOperation::Receive => Input::Receive {
            guest_account_id: &command.input.guest_account_id,
            amount: command.input.amount,
            method: command.input.method.as_str(),
            reference: &command.input.reference,
            shift_id: &command.input.shift_id,
        },
        crate::domain::cashier::PmsCashierOperation::Deposit => Input::Deposit {
            guest_account_id: &command.input.guest_account_id,
            amount: command.input.amount,
            method: command.input.method.as_str(),
            reference: &command.input.reference,
            shift_id: &command.input.shift_id,
        },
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
        record_id: &command.input.guest_account_id,
        input,
    };
    let payload = serde_json::to_vec(&value).map_err(|_| invalid())?;
    Ok(format!("{:x}", Sha256::digest(payload)))
}
