//! Native Billing target evidence commands (`record-operating-cost`,
//! `review-target-capacity`). The caller owns a serializable Control unit; the
//! command locks and CASes the account, validates available evidence, inserts
//! the immutable evidence row, then writes audit/receipt and verifies readback.
use super::BillingFuture;
use super::cost::{AccountSnapshot, AuditEntry, ReceiptSnapshot};
use super::target_rollout::RolloutFacts;
use crate::domain::actor::BillingActor;
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    parse_receipt_result, readback_invalid, receipt_replay, source_invalid, valid_hash,
    version_conflict,
};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_evidence_command::{
    BillingTargetEvidenceCommand, ValidatedCapacity, ValidatedOperatingCost,
    ValidatedTargetEvidence, ValidatedTargetRollout, capacity_already_reviewed, evidence_required,
    extra_approval_required, future_month_required, month_not_closed,
    operating_cost_already_verified, rollout_already_approved, rollout_evidence_incomplete,
    target_assignment_required, target_period_frozen,
};
use crate::domain::target_pricing::month_bounds;
use crate::domain::target_rollout::{TargetRolloutReadiness, previous_month};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

#[derive(Clone, Copy, Debug)]
pub struct RolloutApproval<'a> {
    pub draft: &'a ValidatedTargetRollout,
    pub holding: &'a HoldingId,
    pub shadow_month_1: &'a str,
    pub shadow_month_2: &'a str,
    pub actor: &'a BillingActor,
    pub reason: &'a str,
    pub now: TimestampMillis,
}

pub trait TargetEvidenceRepository: Send {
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

    fn available_evidence<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn insert_operating_cost<'a>(
        &'a mut self,
        draft: &'a ValidatedOperatingCost,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn insert_capacity<'a>(
        &'a mut self,
        draft: &'a ValidatedCapacity,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn extra_target_assignment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn approved_extra_period<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn insert_target_extra<'a>(
        &'a mut self,
        draft: &'a crate::domain::target_evidence_command::ValidatedTargetExtra,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn lock_rollout_sources<'a>(&'a mut self) -> BillingFuture<'a, (), Self::Error>;

    /// Read the two completed shadow months, price, verified operating costs and
    /// capacity review inside the caller's serializable unit. This never writes
    /// and never approves a rollout by itself.
    fn rollout_readiness<'a>(
        &'a mut self,
        facts: RolloutFacts<'a>,
    ) -> BillingFuture<'a, TargetRolloutReadiness, Self::Error>;

    fn insert_rollout_approval<'a>(
        &'a mut self,
        approval: RolloutApproval<'a>,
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

pub async fn execute_target_evidence<R: TargetEvidenceRepository>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &BillingTargetEvidenceCommand,
    repository: &mut R,
    now: TimestampMillis,
    storage_limit: i64,
) -> Result<CommandReceipt, R::Error> {
    actor.require_target_command(target, now)?;
    let validated = command.validate()?;
    let identity = command.identity(actor, target);
    let request_hash = repository.digest(&identity).await?;
    if !valid_hash(&request_hash) {
        return Err(source_invalid().into());
    }
    repository.lock_holding(target).await?;
    repository.lock_command(command.key().as_str()).await?;
    if let Some(receipt) = repository.receipt(command.key().as_str()).await? {
        receipt_replay(
            Some(CommandReceipt {
                digest: receipt.digest.clone(),
                result_json: receipt.result_json.clone(),
            }),
            &request_hash,
        )
        .map_err(R::Error::from)?;
        return Ok(CommandReceipt {
            digest: receipt.digest,
            result_json: receipt.result_json,
        });
    }
    if !repository.holding_exists(target).await? {
        return Err(holding_not_found().into());
    }
    let account = repository
        .account_for_update(target)
        .await?
        .ok_or_else(account_required)?;
    if account.version != command.expected_version() {
        return Err(version_conflict().into());
    }
    let current_month = billing_month(now.get())?;
    match &validated {
        ValidatedTargetEvidence::OperatingCost(draft) => {
            if now.get() < month_bounds(&draft.target_month)?.1 {
                return Err(month_not_closed().into());
            }
            if !repository
                .available_evidence(&draft.evidence_id, target)
                .await?
            {
                return Err(evidence_required().into());
            }
            if !repository
                .insert_operating_cost(draft, target, actor, js_trim(command.reason()), now)
                .await?
            {
                return Err(operating_cost_already_verified().into());
            }
        }
        ValidatedTargetEvidence::Capacity(draft) => {
            if draft.target_month <= current_month {
                return Err(future_month_required().into());
            }
            if !repository
                .available_evidence(&draft.evidence_id, target)
                .await?
            {
                return Err(evidence_required().into());
            }
            if !repository
                .insert_capacity(draft, target, actor, js_trim(command.reason()), now)
                .await?
            {
                return Err(capacity_already_reviewed().into());
            }
        }
        ValidatedTargetEvidence::Extra(draft) => {
            if !repository
                .extra_target_assignment(target, &draft.target_month)
                .await?
            {
                return Err(target_assignment_required().into());
            }
            if repository
                .approved_extra_period(target, &draft.target_month)
                .await?
            {
                return Err(target_period_frozen().into());
            }
            if !repository
                .available_evidence(&draft.evidence_id, target)
                .await?
            {
                return Err(evidence_required().into());
            }
            if !repository
                .insert_target_extra(draft, target, actor, js_trim(command.reason()), now)
                .await?
            {
                return Err(extra_approval_required().into());
            }
        }
        ValidatedTargetEvidence::Rollout(draft) => {
            if draft.target_month <= current_month {
                return Err(future_month_required().into());
            }
            // The two completed shadow cycles are the two months that ended
            // before the current month; the effective month stays in the future.
            let second = previous_month(&current_month, 1)?;
            let first = previous_month(&current_month, 32)?;
            repository.lock_rollout_sources().await?;
            let readiness = repository
                .rollout_readiness(RolloutFacts {
                    holding: target,
                    effective_month: &draft.target_month,
                    shadow_month_1: &first,
                    shadow_month_2: &second,
                    minimum_margin_bps: draft.minimum_margin_bps,
                    now,
                    storage_limit,
                })
                .await?;
            if !readiness.ready {
                return Err(rollout_evidence_incomplete().into());
            }
            if !repository
                .insert_rollout_approval(RolloutApproval {
                    draft,
                    holding: target,
                    shadow_month_1: &first,
                    shadow_month_2: &second,
                    actor,
                    reason: js_trim(command.reason()),
                    now,
                })
                .await?
            {
                return Err(rollout_already_approved().into());
            }
        }
    }
    let version = repository
        .increment_account_version(target, command.expected_version())
        .await?
        .ok_or_else(version_conflict)?;
    if version != command.expected_version() + 1 {
        return Err(readback_invalid().into());
    }
    let details = command.details();
    if !repository
        .insert_audit(
            &AuditEntry {
                key: command.key().as_str(),
                actor,
                target,
                action: command.action(),
                reason: js_trim(command.reason()),
                details_json: &details,
            },
            now,
        )
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    let result = command.result_json();
    if !repository
        .insert_receipt(command.key().as_str(), &request_hash, result, now)
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    let receipt = repository
        .serialized_receipt(command.key().as_str())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence_transfer::evidence_store_unavailable;
    use std::sync::Mutex;

    trait EvidenceBlobCleanup: Send + Sync {
        fn remove_if_sha<'a>(
            &'a self,
            key: &'a str,
            sha: &'a str,
        ) -> BillingFuture<'a, bool, BusinessError>;
    }

    struct UnavailableEvidenceBlobCleanup;

    impl EvidenceBlobCleanup for UnavailableEvidenceBlobCleanup {
        fn remove_if_sha<'a>(
            &'a self,
            _key: &'a str,
            _sha: &'a str,
        ) -> BillingFuture<'a, bool, BusinessError> {
            Box::pin(async { Err(evidence_store_unavailable()) })
        }
    }

    async fn rollback_created_blob<C: EvidenceBlobCleanup + ?Sized>(
        cleanup: &C,
        key: &str,
        sha: &str,
        created: bool,
    ) -> Result<bool, BusinessError> {
        if !created {
            return Ok(false);
        }
        cleanup.remove_if_sha(key, sha).await
    }

    struct FakeCleanup {
        head: Option<String>,
        fail: bool,
        removed: Mutex<Vec<(String, String)>>,
    }

    impl FakeCleanup {
        fn new(head: Option<&str>) -> Self {
            Self {
                head: head.map(|value| value.to_owned()),
                fail: false,
                removed: Mutex::new(Vec::new()),
            }
        }
    }

    impl EvidenceBlobCleanup for FakeCleanup {
        fn remove_if_sha<'a>(
            &'a self,
            key: &'a str,
            sha: &'a str,
        ) -> BillingFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                if self.fail {
                    return Err(evidence_store_unavailable());
                }
                if self.head.as_deref() == Some(sha) {
                    self.removed
                        .lock()
                        .unwrap()
                        .push((key.to_owned(), sha.to_owned()));
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[test]
    fn rollback_created_blob_removes_only_newly_created_matching_blob() {
        let cleanup = FakeCleanup::new(Some("sha1"));
        let removed =
            block_on(rollback_created_blob(&cleanup, "h001/q/ev1", "sha1", true)).unwrap();
        assert!(removed);
        let removed_blobs = cleanup.removed.lock().unwrap();
        assert_eq!(removed_blobs.len(), 1);
        assert_eq!(removed_blobs[0].0, "h001/q/ev1");
        assert_eq!(removed_blobs[0].1, "sha1");
    }

    #[test]
    fn rollback_created_blob_never_touches_preexisting_blob() {
        let cleanup = FakeCleanup::new(Some("sha1"));
        let removed =
            block_on(rollback_created_blob(&cleanup, "h001/q/ev1", "sha1", false)).unwrap();
        assert!(!removed);
        assert!(cleanup.removed.lock().unwrap().is_empty());
    }

    #[test]
    fn rollback_created_blob_keeps_blob_when_sha_no_longer_matches() {
        let cleanup = FakeCleanup::new(Some("other-sha"));
        let removed =
            block_on(rollback_created_blob(&cleanup, "h001/q/ev1", "sha1", true)).unwrap();
        assert!(!removed);
        assert!(cleanup.removed.lock().unwrap().is_empty());
    }

    #[test]
    fn rollback_created_blob_surfaces_cleanup_error_injection() {
        let mut cleanup = FakeCleanup::new(Some("sha1"));
        cleanup.fail = true;
        let result = block_on(rollback_created_blob(&cleanup, "h001/q/ev1", "sha1", true));
        assert!(result.is_err());
        assert!(cleanup.removed.lock().unwrap().is_empty());
    }

    #[test]
    fn unavailable_cleanup_fails_closed() {
        let result = block_on(rollback_created_blob(
            &UnavailableEvidenceBlobCleanup,
            "h001/q/ev1",
            "sha1",
            true,
        ));
        assert!(result.is_err());
    }
}
