//! Native Billing platform-admin commands: `revise-plan`, `assign-target`.
//!
//! Mirrors the retained TypeScript command: platform_admin gate
//! (`require_cost_command`), advisory locks, receipt replay, account-version
//! CAS, then the single owner write, version bump, audit and receipt in the
//! caller's serializable Control transaction. Never calls Stripe and does
//! not advance the billing calendar (the retained advance only created
//! periods; revision/assignment effects do not depend on them).
use super::BillingFuture;
use super::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use crate::domain::actor::BillingActor;
use crate::domain::admin_command::{
    AssignTarget, RevisePlan, plan_version_conflict, target_assignment_exists,
    target_backdate_forbidden, target_price_missing, target_rollout_not_ready,
};
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    parse_receipt_result, readback_invalid, receipt_replay, source_invalid, valid_hash,
    version_conflict,
};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_pricing::month_bounds;
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

#[derive(Clone, Debug)]
pub struct LatestPlanRevision {
    pub revision: i64,
    pub name: String,
}

#[derive(Clone, Copy, Debug)]
pub struct PriceAssign<'a> {
    pub holding: &'a HoldingId,
    pub month: &'a str,
    pub price_id: &'a str,
    pub mode: &'a str,
    pub service_started_at: i64,
    pub actor: &'a BillingActor,
    pub reason: &'a str,
    pub now: TimestampMillis,
}

pub trait BillingAdminCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error>;
    fn lock_holding<'a>(&'a mut self, holding: &'a HoldingId)
    -> BillingFuture<'a, (), Self::Error>;
    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error>;
    fn lock_plan_revision<'a>(&'a mut self) -> BillingFuture<'a, (), Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<AccountSnapshot>, Self::Error>;
    fn latest_plan_revision<'a>(
        &'a mut self,
        plan_id: &'a str,
    ) -> BillingFuture<'a, Option<LatestPlanRevision>, Self::Error>;
    fn insert_plan_revision<'a>(
        &'a mut self,
        plan_id: &'a str,
        revision: i64,
        name: &'a str,
        support_satang: i64,
        effective_month: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn selected_target_price<'a>(
        &'a mut self,
        price_id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;
    fn current_target_price<'a>(
        &'a mut self,
        month: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;
    fn sandbox_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn approved_rollout<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn assign_target_price<'a>(
        &'a mut self,
        assign: PriceAssign<'a>,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> BillingFuture<'a, Option<i64>, Self::Error>;
    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
}

/// Shared prelude: digest, locks, receipt replay, holding/account CAS.
/// Returns `Ok(Some(receipt))` on replay, `Ok(None)` to proceed.
async fn prelude<R: BillingAdminCommandRepository>(
    repository: &mut R,
    key: &str,
    identity: &str,
    target: &HoldingId,
    expected_version: i64,
    request_hash: &mut String,
) -> Result<Option<CommandReceipt>, R::Error> {
    *request_hash = repository.digest(identity).await?;
    if !valid_hash(request_hash) {
        return Err(source_invalid().into());
    }
    repository.lock_holding(target).await?;
    repository.lock_command(key).await?;
    if let Some(receipt) = repository.receipt(key).await? {
        receipt_replay(
            Some(CommandReceipt {
                digest: receipt.digest.clone(),
                result_json: receipt.result_json.clone(),
            }),
            request_hash,
        )
        .map_err(R::Error::from)?;
        return Ok(Some(CommandReceipt {
            digest: receipt.digest,
            result_json: receipt.result_json,
        }));
    }
    if !repository.holding_exists(target).await? {
        return Err(holding_not_found().into());
    }
    let account = repository
        .account_for_update(target)
        .await?
        .ok_or_else(account_required)?;
    if account.version != expected_version {
        return Err(version_conflict().into());
    }
    Ok(None)
}

struct FinishFacts<'a> {
    actor: &'a BillingActor,
    target: &'a HoldingId,
    key: &'a str,
    expected_version: i64,
    action: &'a str,
    reason: &'a str,
    details: &'a str,
    request_hash: &'a str,
    now: TimestampMillis,
}

async fn finish<R: BillingAdminCommandRepository>(
    repository: &mut R,
    facts: FinishFacts<'_>,
) -> Result<CommandReceipt, R::Error> {
    let FinishFacts {
        actor,
        target,
        key,
        expected_version,
        action,
        reason,
        details,
        request_hash,
        now,
    } = facts;
    let version = repository
        .increment_account_version(target, expected_version)
        .await?
        .ok_or_else(version_conflict)?;
    if version != expected_version + 1 {
        return Err(readback_invalid().into());
    }
    if !repository
        .insert_audit(
            &AuditEntry {
                key,
                actor,
                target,
                action,
                reason,
                details_json: details,
            },
            now,
        )
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    let result = crate::domain::command::result_json();
    if !repository
        .insert_receipt(key, request_hash, result, now)
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    let receipt = repository
        .serialized_receipt(key)
        .await?
        .ok_or_else(readback_invalid)?;
    if receipt.digest != request_hash || receipt.result_json != result {
        return Err(readback_invalid().into());
    }
    parse_receipt_result(&receipt.result_json)?;
    Ok(CommandReceipt {
        digest: receipt.digest,
        result_json: receipt.result_json,
    })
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

pub async fn execute_assign_target<R: BillingAdminCommandRepository>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &AssignTarget,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
    actor.require_cost_command(target, now)?;
    let _validated = command.validate()?;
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
    let price_id = match &command.price_id {
        Some(id) => {
            repository
                .selected_target_price(id, &command.target_month)
                .await?
        }
        None => {
            repository
                .current_target_price(&command.target_month)
                .await?
        }
    }
    .ok_or_else(target_price_missing)?;
    let bounds = month_bounds(&command.target_month)?;
    let current_month = billing_month(now.get())?;
    let service_started_at = if command.target_month < current_month {
        bounds.0
    } else {
        bounds.0.max(now.get())
    };
    if command.target_mode == "sandbox_invoice" {
        if command.target_month < current_month {
            return Err(target_backdate_forbidden().into());
        }
        let designated = repository.sandbox_holding(target).await?;
        let rollout = command.target_month > current_month
            && repository
                .approved_rollout(target, &command.target_month)
                .await?;
        if !designated && !rollout {
            return Err(target_rollout_not_ready().into());
        }
    }
    if !repository
        .assign_target_price(PriceAssign {
            holding: target,
            month: &command.target_month,
            price_id: &price_id,
            mode: &command.target_mode,
            service_started_at,
            actor,
            reason: js_trim(&command.reason),
            now,
        })
        .await?
    {
        return Err(target_assignment_exists().into());
    }
    finish(
        repository,
        FinishFacts {
            actor,
            target,
            key: command.key.as_str(),
            expected_version: command.expected_version,
            action: "assign-target",
            reason: js_trim(&command.reason),
            details: &command.details(),
            request_hash: &request_hash,
            now,
        },
    )
    .await
}
