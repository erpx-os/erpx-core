//! Billing `revise-plan` use case: validate, replay-or-lock the latest
//! plan revision, insert the next revision effective next month, then the
//! shared version bump, audit and receipt in the caller's serializable
//! Control transaction. Never calls Stripe.
use crate::application::admin_command::{
    BillingAdminCommandRepository, FinishFacts, finish, prelude,
};
use crate::domain::actor::BillingActor;
use crate::domain::command::{CommandReceipt, js_trim};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_pricing::month_bounds;
use crate::plans::model::{RevisePlan, plan_version_conflict};
use erpx_platform_shared_server::public::{HoldingId, TimestampMillis};

#[derive(Clone, Debug)]
pub struct LatestPlanRevision {
    pub revision: i64,
    pub name: String,
}

pub async fn execute_revise_plan<R: BillingAdminCommandRepository>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &RevisePlan,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
    actor.require_cost_command(target, now)?;
    let validated = command.validate()?;
    let mut request_hash = String::new();
    if let Some(receipt) = prelude(
        repository,
        command.key.as_str(),
        &command.identity(actor, target),
        target,
        command.expected_version,
        &mut request_hash,
    )
    .await?
    {
        return Ok(receipt);
    }
    repository.lock_plan_revision().await?;
    let old = repository
        .latest_plan_revision(&validated.plan_id)
        .await?
        .ok_or_else(plan_version_conflict)?;
    if old.revision != validated.plan_revision {
        return Err(plan_version_conflict().into());
    }
    let effective_month = billing_month(month_bounds(&billing_month(now.get())?)?.1)?;
    if !repository
        .insert_plan_revision(
            &validated.plan_id,
            old.revision + 1,
            &old.name,
            validated.support_satang,
            &effective_month,
            now,
        )
        .await?
    {
        return Err(plan_version_conflict().into());
    }
    finish(
        repository,
        FinishFacts {
            actor,
            target,
            key: command.key.as_str(),
            expected_version: command.expected_version,
            action: "revise-plan",
            reason: js_trim(&command.reason),
            details: &command.details(),
            request_hash: &request_hash,
            now,
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn version_conflict_keeps_its_conflict_contract() {
        let conflict = plan_version_conflict();
        assert_eq!(conflict.code, "PLAN_VERSION_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
    }
}
