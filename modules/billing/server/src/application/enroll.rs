//! Native Billing `enroll` use case: create the first Hosted enrollment.
//!
//! Mirrors the retained TypeScript command order inside the caller's
//! serializable Control transaction: digest/locks/receipt replay, holding
//! check, account ensure + version CAS, the pre-switch `advanceBilling`,
//! the active-enrollment gate, the Stripe customer step (mint only when
//! the account has none), the legacy subscription review, the enrollment
//! insert, a second advance, then version bump, audit and receipt.
//!
//! Neither Stripe step is faked here. The customer mint goes through the
//! existing [`StripeCustomerPort`] and the legacy subscription history
//! through [`StripeLegacySubscriptionsPort`]; both default ports fail
//! closed (`STRIPE_CUSTOMER_PORT_UNAVAILABLE`,
//! `STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE`). A composition-provided
//! subscriptions port must list `status=all&limit=100` subscriptions for
//! the customer and project each `String(status)` plus `has_more`, exactly
//! as the retained command read them; it must never invent an empty
//! history.
use super::BillingFuture;
use super::approve_target::StripeCustomerPort;
use super::cost::{AuditEntry, ReceiptSnapshot};
use crate::domain::actor::BillingActor;
use crate::domain::approve_target::{
    ADVANCE_MAX_ITERATIONS, AdvanceEnrollment, AdvancePlan, billing_plan_missing,
    prorated_support, scheduled_change_details, scheduled_change_kind,
};
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    parse_receipt_result, readback_invalid, receipt_replay, source_invalid, valid_hash,
    version_conflict,
};
use crate::domain::enroll::{
    Enroll, already_enrolled, judge_legacy_subscriptions, stripe_subscriptions_unavailable,
};
use crate::domain::forecast_read::billing_month;
use crate::domain::target_pricing::month_bounds;
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

/// The locked account facts enrollment reads after the version CAS.
#[derive(Clone, Debug)]
pub struct EnrollAccountSnapshot {
    pub version: i64,
    pub customer_id: Option<String>,
}

/// The legacy subscription history projection the retained command read:
/// the list-level `has_more` flag plus each subscription's
/// `String(status)` in list order.
#[derive(Clone, Debug)]
pub struct LegacySubscriptionList {
    pub has_more: bool,
    pub statuses: Vec<String>,
}

/// Composition-provided Stripe legacy subscription history. The native
/// Billing owner has no Stripe client; this port is the only history read
/// and must never return an invented empty list.
pub trait StripeLegacySubscriptionsPort: Send {
    type Error: From<BusinessError> + Send;

    fn legacy_subscriptions<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> BillingFuture<'a, LegacySubscriptionList, Self::Error>;
}

/// Fail-closed default: no Stripe subscriptions port is configured in the
/// owner crate.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableStripeLegacySubscriptions;

impl StripeLegacySubscriptionsPort for UnavailableStripeLegacySubscriptions {
    type Error = BusinessError;

    fn legacy_subscriptions<'a>(
        &'a mut self,
        _customer_id: &'a str,
    ) -> BillingFuture<'a, LegacySubscriptionList, Self::Error> {
        Box::pin(async move { Err(stripe_subscriptions_unavailable()) })
    }
}

pub trait BillingEnrollRepository: Send {
    type Error: From<BusinessError> + Send;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error>;
    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;
    /// The retained prelude's `ensureAccount`: create the account row
    /// (version 0, carrying any beta customer) when it does not exist.
    /// Enrollment is the creation path, so this step is load-bearing.
    fn ensure_account<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<EnrollAccountSnapshot>, Self::Error>;
    fn active_enrollment_for_advance<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<AdvanceEnrollment>, Self::Error>;
    fn latest_enrollment_period_end<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, Option<i64>, Self::Error>;
    fn record_scheduled_change<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        actor: &'a str,
        kind: &'a str,
        reason: &'a str,
        details_json: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn end_enrollment<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn activate_pending_plan<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        plan_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn effective_plan<'a>(
        &'a mut self,
        plan_id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<AdvancePlan>, Self::Error>;
    fn create_billing_period<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        enrollment_id: &'a str,
        month: &'a str,
        start: i64,
        end: i64,
        plan_id: &'a str,
        plan_revision: i64,
        support_satang: i64,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn close_elapsed_periods<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn active_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;
    fn retain_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        customer_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn enroll<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        plan_id: &'a str,
        started_at: i64,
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

/// The retained `advanceBilling` loop, identical to the approve-target
/// copy (`application/approve_target.rs`): with no active enrollment it
/// returns before closing anything. `seed` derives deterministic row ids
/// within the caller's transaction; period inserts are conflict-tolerant.
pub async fn advance_billing<R: BillingEnrollRepository>(
    repository: &mut R,
    holding: &HoldingId,
    now: TimestampMillis,
    seed: &str,
) -> Result<(), R::Error> {
    let Some(mut enrollment) = repository.active_enrollment_for_advance(holding).await? else {
        return Ok(());
    };
    let mut start = match repository
        .latest_enrollment_period_end(&enrollment.id)
        .await?
    {
        Some(end) => end,
        None => enrollment.started_at,
    };
    for safety in 0..ADVANCE_MAX_ITERATIONS {
        if start > now.get() {
            break;
        }
        if enrollment
            .effective_at
            .is_some_and(|effective| start >= effective)
        {
            let details = scheduled_change_details(&enrollment);
            repository
                .record_scheduled_change(
                    &format!("{seed}-sched-{safety}"),
                    holding,
                    "system",
                    scheduled_change_kind(enrollment.pending_end),
                    "Scheduled month-end change applied",
                    &details,
                    now,
                )
                .await?;
            if enrollment.pending_end {
                repository.end_enrollment(&enrollment.id).await?;
                break;
            }
            if let Some(pending) = &enrollment.pending_plan {
                enrollment.plan_id = pending.clone();
            }
            repository
                .activate_pending_plan(&enrollment.id, &enrollment.plan_id.clone())
                .await?;
            enrollment.effective_at = None;
        }
        let month = billing_month(start)?;
        let bounds = month_bounds(&month)?;
        let plan = repository
            .effective_plan(&enrollment.plan_id, &month)
            .await?
            .ok_or_else(billing_plan_missing)?;
        let support = prorated_support(plan.support_satang, start, &month)?;
        repository
            .create_billing_period(
                &format!("{seed}-period-{month}"),
                holding,
                &enrollment.id.clone(),
                &month,
                start,
                bounds.1,
                &plan.id.clone(),
                plan.revision,
                support,
            )
            .await?;
        start = bounds.1;
    }
    repository.close_elapsed_periods(holding, now).await?;
    Ok(())
}

async fn finish<R: BillingEnrollRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    command: &Enroll,
    request_hash: &str,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
    let version = repository
        .increment_account_version(target, command.expected_version)
        .await?
        .ok_or_else(version_conflict)?;
    if version != command.expected_version + 1 {
        return Err(readback_invalid().into());
    }
    let details = command.details();
    if !repository
        .insert_audit(
            &AuditEntry {
                key: command.key.as_str(),
                actor,
                target,
                action: "enroll",
                reason: js_trim(&command.reason),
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
        .insert_receipt(command.key.as_str(), request_hash, result, now)
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    let receipt = repository
        .serialized_receipt(command.key.as_str())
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

pub async fn execute_enroll<
    R: BillingEnrollRepository,
    C: StripeCustomerPort,
    S: StripeLegacySubscriptionsPort,
>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &Enroll,
    repository: &mut R,
    customer_port: &mut C,
    subscriptions_port: &mut S,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error>
where
    R::Error: From<C::Error> + From<S::Error>,
{
    actor.require_target_command(target, now)?;
    let validated = command.validate()?;
    let identity = command.identity(actor, target);
    let request_hash = repository.digest(&identity).await?;
    if !valid_hash(&request_hash) {
        return Err(source_invalid().into());
    }
    repository.lock_holding(target).await?;
    repository.lock_command(command.key.as_str()).await?;
    if let Some(receipt) = repository.receipt(command.key.as_str()).await? {
        receipt_replay(
            Some(CommandReceipt {
                digest: receipt.digest.clone(),
                result_json: receipt.result_json.clone(),
            }),
            &request_hash,
        )
        .map_err(|error: BusinessError| <R::Error as From<BusinessError>>::from(error))?;
        return Ok(CommandReceipt {
            digest: receipt.digest,
            result_json: receipt.result_json,
        });
    }
    if !repository.holding_exists(target).await? {
        return Err(holding_not_found().into());
    }
    repository.ensure_account(target, now).await?;
    let account = repository
        .account_for_update(target)
        .await?
        .ok_or_else(account_required)?;
    if account.version != command.expected_version {
        return Err(version_conflict().into());
    }
    let seed = format!("advance-{}", command.key.as_str());
    advance_billing(repository, target, now, &seed).await?;
    if repository.active_enrollment(target).await?.is_some() {
        return Err(already_enrolled().into());
    }
    let customer_id = match account
        .customer_id
        .as_deref()
        .filter(|customer| !customer.is_empty())
    {
        Some(customer) => customer.to_owned(),
        None => {
            let minted: String = customer_port.ensure_customer(target, actor).await?;
            if minted.is_empty() {
                return Err(readback_invalid().into());
            }
            repository.retain_customer(target, &minted).await?;
            minted
        }
    };
    let history = subscriptions_port
        .legacy_subscriptions(&customer_id)
        .await?;
    judge_legacy_subscriptions(history.has_more, &history.statuses)?;
    repository
        .enroll(
            &format!("enroll-{}", command.key.as_str()),
            target,
            &validated.plan_id,
            now.get(),
        )
        .await?;
    advance_billing(repository, target, now, &seed).await?;
    finish(repository, actor, target, command, &request_hash, now).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::approve_target::UnavailableStripeCustomer;
    use erpx_platform_shared_server::public::{
        AssignmentId, BusinessError, CommandKey, UserId,
    };

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Default)]
    struct FakeRepo {
        calls: Vec<String>,
        digest_value: Option<String>,
        holding_exists: bool,
        account: Option<EnrollAccountSnapshot>,
        preset_receipt: Option<ReceiptSnapshot>,
        stored_receipt: Option<ReceiptSnapshot>,
        enrollment_for_advance: Option<AdvanceEnrollment>,
        enroll_sets_advance: bool,
        plan_missing: bool,
        active_enrollment_id: Option<String>,
        retained_customer: Option<String>,
        enrolled: Option<(String, String, i64)>,
        periods: Vec<String>,
        closed_elapsed: usize,
        audits: Vec<String>,
    }

    fn default_repo() -> FakeRepo {
        FakeRepo {
            holding_exists: true,
            account: Some(EnrollAccountSnapshot {
                version: 2,
                customer_id: Some("cus-existing".into()),
            }),
            enroll_sets_advance: true,
            ..Default::default()
        }
    }

    fn snapshot(customer: Option<&str>) -> EnrollAccountSnapshot {
        EnrollAccountSnapshot {
            version: 2,
            customer_id: customer.map(str::to_owned),
        }
    }

    struct RecordingCustomerPort {
        customer: String,
        calls: usize,
    }

    impl StripeCustomerPort for RecordingCustomerPort {
        type Error = BusinessError;

        fn ensure_customer<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _actor: &'a BillingActor,
        ) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move {
                self.calls += 1;
                Ok(self.customer.clone())
            })
        }
    }

    struct FakeSubscriptionsPort {
        result: Result<LegacySubscriptionList, BusinessError>,
        seen: Vec<String>,
    }

    impl StripeLegacySubscriptionsPort for FakeSubscriptionsPort {
        type Error = BusinessError;

        fn legacy_subscriptions<'a>(
            &'a mut self,
            customer_id: &'a str,
        ) -> BillingFuture<'a, LegacySubscriptionList, Self::Error> {
            Box::pin(async move {
                self.seen.push(customer_id.to_owned());
                match &self.result {
                    Ok(list) => Ok(list.clone()),
                    Err(error) => Err(error.clone()),
                }
            })
        }
    }

    fn empty_history() -> FakeSubscriptionsPort {
        FakeSubscriptionsPort {
            result: Ok(LegacySubscriptionList {
                has_more: false,
                statuses: vec![],
            }),
            seen: vec![],
        }
    }

    impl BillingEnrollRepository for FakeRepo {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, _value: &'a str) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move {
                Ok(self.digest_value.clone().unwrap_or_else(|| HASH.to_owned()))
            })
        }
        fn lock_holding<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("lock_holding".into());
                Ok(())
            })
        }
        fn lock_command<'a>(&'a mut self, _key: &'a str) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("lock_command".into());
                Ok(())
            })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.preset_receipt.clone()) })
        }
        fn holding_exists<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.holding_exists) })
        }
        fn ensure_account<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("ensure_account".into());
                if self.account.is_none() {
                    self.account = Some(EnrollAccountSnapshot {
                        version: 0,
                        customer_id: None,
                    });
                }
                Ok(())
            })
        }
        fn account_for_update<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<EnrollAccountSnapshot>, Self::Error> {
            Box::pin(async move {
                self.calls.push("account_for_update".into());
                Ok(self.account.clone())
            })
        }
        fn active_enrollment_for_advance<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<AdvanceEnrollment>, Self::Error> {
            Box::pin(async move { Ok(self.enrollment_for_advance.clone()) })
        }
        fn latest_enrollment_period_end<'a>(
            &'a mut self,
            _enrollment_id: &'a str,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn record_scheduled_change<'a>(
            &'a mut self,
            _id: &'a str,
            _holding: &'a HoldingId,
            _actor: &'a str,
            kind: &'a str,
            _reason: &'a str,
            _details_json: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("scheduled:{kind}"));
                Ok(true)
            })
        }
        fn end_enrollment<'a>(
            &'a mut self,
            _enrollment_id: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn activate_pending_plan<'a>(
            &'a mut self,
            _enrollment_id: &'a str,
            plan_id: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("activate:{plan_id}"));
                Ok(true)
            })
        }
        fn effective_plan<'a>(
            &'a mut self,
            plan_id: &'a str,
            _month: &'a str,
        ) -> BillingFuture<'a, Option<AdvancePlan>, Self::Error> {
            Box::pin(async move {
                Ok(if self.plan_missing {
                    None
                } else {
                    Some(AdvancePlan {
                        id: plan_id.to_owned(),
                        revision: 1,
                        support_satang: 50_000,
                    })
                })
            })
        }
        fn create_billing_period<'a>(
            &'a mut self,
            _id: &'a str,
            _holding: &'a HoldingId,
            _enrollment_id: &'a str,
            month: &'a str,
            _start: i64,
            _end: i64,
            _plan_id: &'a str,
            _plan_revision: i64,
            _support_satang: i64,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.periods.push(month.to_owned());
                Ok(true)
            })
        }
        fn close_elapsed_periods<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.closed_elapsed += 1;
                Ok(true)
            })
        }
        fn active_enrollment<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(self.active_enrollment_id.clone()) })
        }
        fn retain_customer<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            customer_id: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.retained_customer = Some(customer_id.to_owned());
                if let Some(account) = &mut self.account {
                    account.customer_id = Some(customer_id.to_owned());
                }
                Ok(true)
            })
        }
        fn enroll<'a>(
            &'a mut self,
            id: &'a str,
            _holding: &'a HoldingId,
            plan_id: &'a str,
            started_at: i64,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.enrolled = Some((
                    id.to_owned(),
                    plan_id.to_owned(),
                    started_at,
                ));
                if self.enroll_sets_advance {
                    self.enrollment_for_advance = Some(AdvanceEnrollment {
                        id: id.to_owned(),
                        plan_id: plan_id.to_owned(),
                        started_at,
                        pending_plan: None,
                        pending_end: false,
                        effective_at: None,
                    });
                }
                Ok(true)
            })
        }
        fn increment_account_version<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            expected_version: i64,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(Some(expected_version + 1)) })
        }
        fn insert_audit<'a>(
            &'a mut self,
            entry: &'a AuditEntry<'a>,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.audits.push(entry.action.to_owned());
                Ok(true)
            })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            key: &'a str,
            digest: &'a str,
            result_json: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.stored_receipt = Some(ReceiptSnapshot {
                    digest: digest.to_owned(),
                    result_json: result_json.to_owned(),
                });
                let _ = key;
                Ok(true)
            })
        }
        fn serialized_receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.stored_receipt.clone()) })
        }
    }

    fn actor() -> BillingActor {
        BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        }
    }

    fn command() -> Enroll {
        Enroll {
            key: CommandKey::new("billing:enroll:1").unwrap(),
            expected_version: 2,
            reason: "Start hosted support".into(),
            plan_id: Some("standard".into()),
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_791_216_000_000)
    }

    fn target() -> HoldingId {
        HoldingId::new("h001").unwrap()
    }

    async fn run(
        repo: &mut FakeRepo,
        customer: &mut impl StripeCustomerPort<Error = BusinessError>,
        subscriptions: &mut FakeSubscriptionsPort,
    ) -> Result<CommandReceipt, BusinessError> {
        execute_enroll(
            &actor(),
            &target(),
            &command(),
            repo,
            customer,
            subscriptions,
            now(),
        )
        .await
    }

    #[tokio::test]
    async fn enrolls_existing_customer_and_advances_the_new_enrollment() {
        let mut repo = default_repo();
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let receipt = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        assert_eq!(
            repo.enrolled,
            Some((
                "enroll-billing:enroll:1".into(),
                "standard".into(),
                now().get()
            ))
        );
        assert_eq!(repo.periods, vec![billing_month(now().get()).unwrap()]);
        assert_eq!(repo.closed_elapsed, 1);
        assert_eq!(repo.audits, vec!["enroll"]);
        assert_eq!(subscriptions.seen, vec!["cus-existing"]);
        assert!(repo.retained_customer.is_none());
        let ensure_at = repo.calls.iter().position(|c| c == "ensure_account").unwrap();
        let account_at = repo
            .calls
            .iter()
            .position(|c| c == "account_for_update")
            .unwrap();
        assert!(ensure_at < account_at, "ensure precedes the locked read");
    }

    #[tokio::test]
    async fn mints_and_retains_a_customer_when_the_account_has_none() {
        let mut repo = default_repo();
        repo.account = Some(snapshot(None));
        let mut customer = RecordingCustomerPort {
            customer: "cus-minted".into(),
            calls: 0,
        };
        let mut subscriptions = empty_history();
        run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap();
        assert_eq!(customer.calls, 1);
        assert_eq!(repo.retained_customer.as_deref(), Some("cus-minted"));
        assert_eq!(subscriptions.seen, vec!["cus-minted"]);
        assert!(repo.enrolled.is_some());
    }

    #[tokio::test]
    async fn unavailable_customer_port_fails_closed_only_when_a_mint_is_required() {
        let mut repo = default_repo();
        repo.account = Some(snapshot(None));
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let error = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap_err();
        assert_eq!(error.code, "STRIPE_CUSTOMER_PORT_UNAVAILABLE");
        assert!(repo.enrolled.is_none());
        assert!(subscriptions.seen.is_empty());
    }

    #[tokio::test]
    async fn unavailable_subscriptions_port_fails_closed_before_enrolling() {
        let mut repo = default_repo();
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = UnavailableStripeLegacySubscriptions;
        let error = execute_enroll(
            &actor(),
            &target(),
            &command(),
            &mut repo,
            &mut customer,
            &mut subscriptions,
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE");
        assert!(repo.enrolled.is_none());
    }

    #[tokio::test]
    async fn legacy_history_gates_keep_retained_codes() {
        for (has_more, statuses, code) in [
            (true, vec![], "LEGACY_REVIEW_REQUIRED"),
            (false, vec!["active".to_owned()], "LEGACY_ACTIVE"),
            (
                false,
                vec!["canceled".to_owned(), "past_due".to_owned()],
                "LEGACY_ACTIVE",
            ),
        ] {
            let mut repo = default_repo();
            let mut customer = UnavailableStripeCustomer;
            let mut subscriptions = FakeSubscriptionsPort {
                result: Ok(LegacySubscriptionList { has_more, statuses }),
                seen: vec![],
            };
            let error = run(&mut repo, &mut customer, &mut subscriptions)
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert!(repo.enrolled.is_none(), "no enrollment behind a legacy gate");
        }
        // Canceled / incomplete_expired history passes, as retained.
        let mut repo = default_repo();
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = FakeSubscriptionsPort {
            result: Ok(LegacySubscriptionList {
                has_more: false,
                statuses: vec!["canceled".into(), "incomplete_expired".into()],
            }),
            seen: vec![],
        };
        run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap();
        assert!(repo.enrolled.is_some());
    }

    #[tokio::test]
    async fn already_enrolled_wins_before_any_stripe_step() {
        let mut repo = default_repo();
        repo.active_enrollment_id = Some("enroll-existing".into());
        let mut customer = RecordingCustomerPort {
            customer: "cus-x".into(),
            calls: 0,
        };
        let mut subscriptions = empty_history();
        let error = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ALREADY_ENROLLED");
        assert_eq!(error.message, "A Hosted enrollment already exists.");
        assert_eq!(customer.calls, 0);
        assert!(subscriptions.seen.is_empty());
        assert!(repo.enrolled.is_none());
    }

    #[tokio::test]
    async fn gate_version_and_receipt_edges_keep_retained_codes() {
        // Platform actors are never Holding owners: retained 403.
        let mut repo = default_repo();
        let mut platform = actor();
        platform.platform = true;
        platform.role = "platform_admin".into();
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let error = execute_enroll(
            &platform,
            &target(),
            &command(),
            &mut repo,
            &mut customer,
            &mut subscriptions,
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "FORBIDDEN");

        // Version CAS.
        let mut repo = default_repo();
        repo.account = Some(EnrollAccountSnapshot {
            version: 9,
            customer_id: Some("cus-existing".into()),
        });
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let error = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap_err();
        assert_eq!(error.code, "VERSION_CONFLICT");
        assert!(repo.enrolled.is_none());

        // Receipt replay returns without re-enrolling.
        let mut repo = default_repo();
        repo.preset_receipt = Some(ReceiptSnapshot {
            digest: HASH.into(),
            result_json: "{\"ok\":true}".into(),
        });
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let receipt = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        assert!(repo.enrolled.is_none());

        // A foreign digest under the same key conflicts.
        let mut repo = default_repo();
        repo.preset_receipt = Some(ReceiptSnapshot {
            digest: "b".repeat(64),
            result_json: "{\"ok\":true}".into(),
        });
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let error = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap_err();
        assert_eq!(error.code, "KEY_CONFLICT");
    }

    #[tokio::test]
    async fn missing_plan_never_touches_the_repository() {
        let mut repo = default_repo();
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let mut cmd = command();
        cmd.plan_id = None;
        let error = execute_enroll(
            &actor(),
            &target(),
            &cmd,
            &mut repo,
            &mut customer,
            &mut subscriptions,
            now(),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PLAN_REQUIRED");
        assert!(repo.calls.is_empty(), "validation precedes every lock/read");
        assert!(repo.enrolled.is_none());
    }

    #[tokio::test]
    async fn second_advance_names_a_missing_effective_plan() {
        let mut repo = default_repo();
        repo.plan_missing = true;
        let mut customer = UnavailableStripeCustomer;
        let mut subscriptions = empty_history();
        let error = run(&mut repo, &mut customer, &mut subscriptions)
            .await
            .unwrap_err();
        assert_eq!(error.code, "BILLING_PLAN_MISSING");
        // The enrollment insert happened before the retained second advance.
        assert!(repo.enrolled.is_some());
        assert!(repo.audits.is_empty(), "no audit behind a failed advance");
    }
}
