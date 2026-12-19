//! Native Billing Hosted enrollment commands: `change-plan`,
//! `cancel-hosted`, `withdraw`.
//!
//! Mirrors the retained TypeScript command: Holding-owner gate
//! (`require_target_command`, the exact non-platform actor set the retained
//! command required), advisory locks, receipt replay, account-version CAS,
//! then the single schedule write, version bump, audit and receipt in the
//! caller's serializable Control transaction. Never calls Stripe and does
//! not advance the billing calendar (the retained advance only created
//! periods; the scheduled pending change does not depend on them).
use super::BillingFuture;
use super::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use crate::domain::actor::BillingActor;
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    parse_receipt_result, readback_invalid, receipt_replay, source_invalid, valid_hash,
    version_conflict,
};
use crate::domain::enrollment_command::{EnrollmentCommand, not_enrolled};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_pricing::month_bounds;
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

pub trait BillingEnrollmentCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error>;
    fn lock_holding<'a>(&'a mut self, holding: &'a HoldingId)
    -> BillingFuture<'a, (), Self::Error>;
    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error>;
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
    fn active_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;
    fn schedule_enrollment_change<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        pending_plan: Option<&'a str>,
        pending_end: bool,
        effective_at: Option<i64>,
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
async fn prelude<R: BillingEnrollmentCommandRepository>(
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

async fn finish<R: BillingEnrollmentCommandRepository>(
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

pub async fn execute_enrollment_command<R: BillingEnrollmentCommandRepository>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &EnrollmentCommand,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
    actor.require_target_command(target, now)?;
    let validated = command.validate()?;
    let mut request_hash = String::new();
    if let Some(receipt) = prelude(
        repository,
        command.key().as_str(),
        &command.identity(actor, target),
        target,
        command.expected_version(),
        &mut request_hash,
    )
    .await?
    {
        return Ok(receipt);
    }
    let enrollment_id = repository
        .active_enrollment(target)
        .await?
        .ok_or_else(not_enrolled)?;
    // `withdraw` clears the scheduled change immediately; the other two
    // schedule it for the current month-end, exactly as retained.
    let effective_at = if command.action() == "withdraw" {
        None
    } else {
        Some(month_bounds(&billing_month(now.get())?)?.1)
    };
    if !repository
        .schedule_enrollment_change(
            &enrollment_id,
            validated.pending_plan.as_deref(),
            validated.pending_end,
            effective_at,
        )
        .await?
    {
        return Err(not_enrolled().into());
    }
    finish(
        repository,
        FinishFacts {
            actor,
            target,
            key: command.key().as_str(),
            expected_version: command.expected_version(),
            action: command.action(),
            reason: js_trim(command.reason()),
            details: &command.details(),
            request_hash: &request_hash,
            now,
        },
    )
    .await
}
