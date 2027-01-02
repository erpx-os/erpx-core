//! Native Billing `approve-target` use case and the `advanceBilling` loop.
//!
//! Mirrors the retained TypeScript command order inside the caller's
//! serializable Control transaction: digest/locks/receipt replay, holding
//! and account-version CAS, the pre-command advance, the target-snapshot
//! lock, the exact target-period read, the shadow/rollout/completeness/
//! already-issued gates, the rating freeze, a second advance, the legacy
//! and month-invoice gates, target enrollment (with a third advance) when
//! absent, the closed-period and auto-pay consent gates, the Stripe
//! customer step, then invoice insert, rating approval and the issue job.
//!
//! The Stripe customer mint is NOT faked here: when the account already
//! has a customer the retained `customer()` helper made no provider call,
//! and when it has none the mint goes through [`StripeCustomerPort`]. The
//! default port ([`UnavailableStripeCustomer`]) fails closed with
//! `STRIPE_CUSTOMER_PORT_UNAVAILABLE`; a composition-provided port must
//! create the Stripe customer with `metadata[holding_id]`, idempotency key
//! `erpx-billing-customer-{holding}` and return its id for retention.
use super::BillingFuture;
use super::cost::{AuditEntry, ReceiptSnapshot};
use super::target::{TargetBillingRepository, read_target_billing_period};
use super::target_rate_command::RateTargetDraft;
use crate::domain::actor::BillingActor;
use crate::domain::approve_target::{
    ADVANCE_MAX_ITERATIONS, AdvanceEnrollment, AdvancePlan, ApproveTarget, ValidatedApproveTarget,
    already_issued, billing_plan_missing, build_target_invoice_lines, consent_required,
    legacy_enrollment_active, month_already_invoiced, prorated_support, scheduled_change_details,
    scheduled_change_kind, stripe_customer_unavailable, target_period_incomplete,
    target_period_missing, target_rollout_not_ready, target_shadow_only,
};
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    parse_receipt_result, readback_invalid, receipt_replay, source_invalid, valid_hash,
    version_conflict,
};
use crate::domain::forecast_read::billing_month;
use crate::domain::target::TargetBillingPeriodView;
use crate::domain::target_pricing::month_bounds;
use crate::domain::target_rate_command::{assignment_required, license_required};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

/// The locked account facts the approval reads after the version CAS.
#[derive(Clone, Debug)]
pub struct ApproveAccountSnapshot {
    pub version: i64,
    pub payment_mode: String,
    pub consent_at: Option<i64>,
    pub card_json: Option<String>,
    pub customer_id: Option<String>,
}

/// The closed billing period the approval freezes its invoice against.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetPeriodRow {
    pub id: String,
    pub closed_at: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
pub struct ScheduledChange<'a> {
    pub id: &'a str,
    pub holding: &'a HoldingId,
    pub actor: &'a str,
    pub kind: &'a str,
    pub reason: &'a str,
    pub details_json: &'a str,
    pub now: TimestampMillis,
}

#[derive(Clone, Copy, Debug)]
pub struct NewPeriod<'a> {
    pub id: &'a str,
    pub holding: &'a HoldingId,
    pub enrollment_id: &'a str,
    pub month: &'a str,
    pub start: i64,
    pub end: i64,
    pub plan_id: &'a str,
    pub plan_revision: i64,
    pub support_satang: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct InvoiceInsert<'a> {
    pub id: &'a str,
    pub holding: &'a HoldingId,
    pub period_id: &'a str,
    pub total_satang: i64,
    pub lines_json: &'a str,
    pub payment_mode: &'a str,
    pub now: TimestampMillis,
    pub actor: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct ApproveFacts<'a> {
    pub actor: &'a BillingActor,
    pub target: &'a HoldingId,
    pub command: &'a ApproveTarget,
    pub validated: &'a ValidatedApproveTarget,
    pub period: &'a TargetBillingPeriodView,
    pub account: &'a ApproveAccountSnapshot,
    pub request_hash: &'a str,
    pub now: TimestampMillis,
}

/// Composition-provided Stripe customer mint. The native Billing owner has
/// no Stripe client; this port is the only mint path and must never return
/// an invented customer id.
pub trait StripeCustomerPort: Send {
    type Error: From<BusinessError> + Send;

    fn ensure_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        actor: &'a BillingActor,
    ) -> BillingFuture<'a, String, Self::Error>;
}

/// Fail-closed default: no Stripe mint is configured in the owner crate.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableStripeCustomer;

impl StripeCustomerPort for UnavailableStripeCustomer {
    type Error = BusinessError;

    fn ensure_customer<'a>(
        &'a mut self,
        _holding: &'a HoldingId,
        _actor: &'a BillingActor,
    ) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move { Err(stripe_customer_unavailable()) })
    }
}

pub trait ApproveTargetRepository: TargetBillingRepository {
    fn license_entitled<'a>(
        &'a mut self,
        actor: &'a BillingActor,
        target: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;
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
    ) -> BillingFuture<'a, Option<ApproveAccountSnapshot>, Self::Error>;
    fn record_rating_run<'a>(
        &'a mut self,
        draft: &'a RateTargetDraft,
        actor: &'a BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn retain_rated_period<'a>(
        &'a mut self,
        draft: &'a RateTargetDraft,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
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
        change: ScheduledChange<'a>,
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
        period: NewPeriod<'a>,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn close_elapsed_periods<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn lock_target_snapshot<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
    fn active_target_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;
    fn enroll_target<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        started_at: i64,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn target_period<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<TargetPeriodRow>, Self::Error>;
    fn retain_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        customer_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn insert_target_invoice<'a>(
        &'a mut self,
        invoice: InvoiceInsert<'a>,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn approve_target_rating<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
        actor: &'a str,
        now: TimestampMillis,
        reason: &'a str,
        invoice_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
    fn queue_target_issue<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        invoice_id: &'a str,
        now: TimestampMillis,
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

/// The retained `advanceBilling` loop. With no active enrollment it
/// returns before closing anything, exactly as retained. Otherwise it
/// applies at most one scheduled change per month boundary, creates one
/// period per elapsed month (bounded at 1200 iterations), then closes
/// elapsed periods. `seed` derives deterministic row ids within the
/// caller's transaction; period inserts are conflict-tolerant.
pub async fn advance_billing<R: ApproveTargetRepository>(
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
                .record_scheduled_change(ScheduledChange {
                    id: &format!("{seed}-sched-{safety}"),
                    holding,
                    actor: "system",
                    kind: scheduled_change_kind(enrollment.pending_end),
                    reason: "Scheduled month-end change applied",
                    details_json: &details,
                    now,
                })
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
            .create_billing_period(NewPeriod {
                id: &format!("{seed}-period-{month}"),
                holding,
                enrollment_id: &enrollment.id.clone(),
                month: &month,
                start,
                end: bounds.1,
                plan_id: &plan.id.clone(),
                plan_revision: plan.revision,
                support_satang: support,
            })
            .await?;
        start = bounds.1;
    }
    repository.close_elapsed_periods(holding, now).await?;
    Ok(())
}

fn rating_draft(
    derived_id: &str,
    period: &TargetBillingPeriodView,
) -> Result<RateTargetDraft, BusinessError> {
    let assignment = period.assignment.as_ref().ok_or_else(assignment_required)?;
    let price = period.price.as_ref().ok_or_else(assignment_required)?;
    let bounds = month_bounds(&period.month)?;
    Ok(RateTargetDraft {
        id: derived_id.to_owned(),
        holding_id: period.holding_id.clone(),
        month: period.month.clone(),
        price_id: price.id.clone(),
        assignment_month: assignment.effective_month.clone(),
        mode: assignment.mode.clone(),
        snapshot_id: period
            .completeness
            .meter_snapshot_id
            .clone()
            .unwrap_or_else(|| "missing".into()),
        service_start: bounds.0.max(assignment.service_started_at),
        service_end: bounds.1,
        state: if period.completeness.ready {
            "ready".into()
        } else {
            "held".into()
        },
        missing_json: serde_json::to_string(&period.completeness.missing)
            .map_err(|_| source_invalid())?,
        lines_json: serde_json::to_string(&period.lines).map_err(|_| source_invalid())?,
        total_satang: period.total_satang,
    })
}

async fn finish<R: ApproveTargetRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    command: &ApproveTarget,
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
                action: "approve-target",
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

/// The approval body after the prelude, the pre-advance, the snapshot lock
/// and the exact target-period read. `period` is the domain judgement over
/// the locked snapshot; `account` is the locked account row. Split from
/// [`execute_approve_target`] so the retained gate order stays testable
/// without rebuilding measured-evidence source rows.
pub async fn approve_target_with_period<R: ApproveTargetRepository, C: StripeCustomerPort>(
    facts: ApproveFacts<'_>,
    repository: &mut R,
    customer_port: &mut C,
) -> Result<CommandReceipt, R::Error>
where
    R::Error: From<C::Error>,
{
    let ApproveFacts {
        actor,
        target,
        command,
        validated,
        period,
        account,
        request_hash,
        now,
    } = facts;
    let month = validated.target_month.as_str();
    actor.require_cost_command(target, now)?;
    if !repository.license_entitled(actor, target).await? {
        return Err(license_required().into());
    }
    if account.version != command.expected_version {
        return Err(version_conflict().into());
    }
    if period.holding_id != target.as_str()
        || period.month != month
        || command.target_month.as_deref() != Some(month)
    {
        return Err(source_invalid().into());
    }
    if period
        .assignment
        .as_ref()
        .is_none_or(|assignment| assignment.mode != "sandbox_invoice")
    {
        return Err(target_shadow_only().into());
    }
    if !repository.rollout_eligibility(target, month).await? {
        return Err(target_rollout_not_ready().into());
    }
    if !period.completeness.ready || period.total_satang.is_none() {
        return Err(target_period_incomplete(&period.completeness.missing).into());
    }
    if period.invoice.is_some() || repository.approved_rating(target, month).await?.is_some() {
        return Err(already_issued().into());
    }
    if period
        .completeness
        .meter_snapshot_id
        .as_deref()
        .is_none_or(|snapshot| snapshot.is_empty())
    {
        return Err(source_invalid().into());
    }
    if let (Some(assignment), Some(price)) = (period.assignment.as_ref(), period.price.as_ref()) {
        if assignment.price_id != price.id
            || assignment.effective_month.as_str() > month
            || price.effective_month.as_str() > month
        {
            return Err(source_invalid().into());
        }
    }
    let bounds = month_bounds(month)?;
    let draft = rating_draft(&format!("approve-rating-{}", command.key.as_str()), period)?;
    repository
        .record_rating_run(&draft, actor, js_trim(&command.reason), now)
        .await?;
    if !repository.retain_rated_period(&draft, now).await? {
        return Err(already_issued().into());
    }
    let seed = format!("advance-{}", command.key.as_str());
    advance_billing(repository, target, now, &seed).await?;
    if repository
        .legacy_enrollment_overlap(target, bounds.0, bounds.1)
        .await?
    {
        return Err(legacy_enrollment_active().into());
    }
    if repository.month_invoices(target, month).await? {
        return Err(month_already_invoiced().into());
    }
    let assignment = period.assignment.as_ref().ok_or_else(assignment_required)?;
    let service_start = bounds.0.max(assignment.service_started_at);
    let mut enrollment_id = repository.active_target_enrollment(target).await?;
    if enrollment_id.is_none() {
        repository
            .enroll_target(
                &format!("target-enroll-{}", command.key.as_str()),
                target,
                service_start,
            )
            .await?;
        advance_billing(repository, target, now, &seed).await?;
        enrollment_id = repository.active_target_enrollment(target).await?;
    }
    let period_row = match enrollment_id.as_deref() {
        Some(id) => repository.target_period(id, month).await?,
        None => None,
    };
    let period_row = match period_row {
        Some(row) if row.closed_at.is_some() => row,
        _ => return Err(target_period_missing().into()),
    };
    if !matches!(account.payment_mode.as_str(), "manual" | "auto") {
        return Err(source_invalid().into());
    }
    if account.payment_mode == "auto"
        && (account.consent_at.is_none()
            || account
                .card_json
                .as_deref()
                .is_none_or(|card| card.is_empty()))
    {
        return Err(consent_required().into());
    }
    if account
        .customer_id
        .as_deref()
        .is_none_or(|customer| customer.is_empty())
    {
        let minted: String = customer_port.ensure_customer(target, actor).await?;
        if minted.is_empty() {
            return Err(readback_invalid().into());
        }
        repository.retain_customer(target, &minted).await?;
    }
    let invoice_lines = build_target_invoice_lines(&period.lines, month, service_start, bounds.1)?;
    let lines_json = serde_json::to_string(&invoice_lines).map_err(|_| source_invalid())?;
    let total = period
        .total_satang
        .ok_or_else(|| target_period_incomplete(&period.completeness.missing))?;
    let invoice_id = format!("approve-target-invoice-{}", command.key.as_str());
    if repository.approved_rating(target, month).await?.is_some() {
        return Err(already_issued().into());
    }
    if !repository
        .insert_target_invoice(InvoiceInsert {
            id: &invoice_id,
            holding: target,
            period_id: &period_row.id,
            total_satang: total,
            lines_json: &lines_json,
            payment_mode: &account.payment_mode,
            now,
            actor: actor.user_id.as_str(),
        })
        .await?
    {
        return Err(readback_invalid().into());
    }
    if !repository
        .approve_target_rating(
            target,
            month,
            actor.user_id.as_str(),
            now,
            js_trim(&command.reason),
            &invoice_id,
        )
        .await?
    {
        return Err(already_issued().into());
    }
    repository
        .queue_target_issue(&format!("issue-{invoice_id}"), target, &invoice_id, now)
        .await?;
    finish(repository, actor, target, command, request_hash, now).await
}

pub async fn execute_approve_target<R: ApproveTargetRepository, C: StripeCustomerPort>(
    actor: &BillingActor,
    target: &HoldingId,
    command: &ApproveTarget,
    repository: &mut R,
    customer_port: &mut C,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error>
where
    R::Error: From<C::Error>,
{
    actor.require_cost_command(target, now)?;
    let validated = command.validate()?;
    if !repository.license_entitled(actor, target).await? {
        return Err(license_required().into());
    }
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
    let account = repository
        .account_for_update(target)
        .await?
        .ok_or_else(account_required)?;
    if account.version != command.expected_version {
        return Err(version_conflict().into());
    }
    let seed = format!("advance-{}", command.key.as_str());
    advance_billing(repository, target, now, &seed).await?;
    repository
        .lock_target_snapshot(target, &validated.target_month)
        .await?;
    let period =
        read_target_billing_period(repository, target, &validated.target_month, now).await?;
    approve_target_with_period(
        ApproveFacts {
            actor,
            target,
            command,
            validated: &validated,
            period: &period,
            account: &account,
            request_hash: &request_hash,
            now,
        },
        repository,
        customer_port,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::target::{
        ApprovedRatingRow, MeasuredAi, MeasuredOperatingCosts, MeasuredSeats, MeasuredStorage,
        OperatingCategories, OperatingCategory, PeriodApproval, PeriodAssignment,
        PeriodCompleteness, TargetMeasuredEvidence, TargetPriceView, TargetRatedLine,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CommandKey, FailureKind, UserId};
    use std::collections::HashMap;
    use std::future::Future;

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Default)]
    struct FakeRepo {
        entitled: bool,
        calls: Vec<String>,
        enrollment: Option<AdvanceEnrollment>,
        latest_end: Option<i64>,
        plans: HashMap<String, AdvancePlan>,
        rollout: bool,
        approved_rating: Option<ApprovedRatingRow>,
        approved_after_retain: Option<ApprovedRatingRow>,
        retain_calls: usize,
        legacy: bool,
        month_invoiced: bool,
        target_enrollment: Option<String>,
        enroll_sets_target: bool,
        target_period_row: Option<TargetPeriodRow>,
        retain_rated: bool,
        approve_rating_ok: bool,
        insert_invoice_ok: bool,
        holding_exists: bool,
        account: Option<ApproveAccountSnapshot>,
        preset_receipt: Option<ReceiptSnapshot>,
        stored_receipt: Option<ReceiptSnapshot>,
        created_periods: Vec<(String, i64, i64, i64, i64)>,
        scheduled: Vec<String>,
        ended: Vec<String>,
        activated: Vec<(String, String)>,
        closed: usize,
        retained_customer: Vec<String>,
        inserted_invoice: Option<(String, i64, String, String)>,
        queued_issue: Option<String>,
    }

    fn account(customer: Option<&str>) -> ApproveAccountSnapshot {
        ApproveAccountSnapshot {
            version: 2,
            payment_mode: "manual".into(),
            consent_at: None,
            card_json: None,
            customer_id: customer.map(str::to_owned),
        }
    }

    fn happy_repo() -> FakeRepo {
        FakeRepo {
            entitled: true,
            rollout: true,
            target_enrollment: Some("enroll-1".into()),
            target_period_row: Some(TargetPeriodRow {
                id: "period-1".into(),
                closed_at: Some(123),
            }),
            retain_rated: true,
            approve_rating_ok: true,
            insert_invoice_ok: true,
            holding_exists: true,
            account: Some(account(Some("cus-existing"))),
            ..Default::default()
        }
    }

    struct RecordingPort {
        customer: String,
        calls: usize,
    }

    impl StripeCustomerPort for RecordingPort {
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

    impl TargetBillingRepository for FakeRepo {
        type Error = BusinessError;
        fn operating_costs(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<
            Output = Result<Vec<crate::domain::target::OperatingCostsRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(vec![]))
        }
        fn measured_snapshot(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Option<crate::domain::target::SnapshotRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(None))
        }
        fn current_seats(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<
            Output = Result<Option<crate::domain::target::CurrentSeatsRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(None))
        }
        fn measured_meters(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Vec<crate::domain::target::EvidenceMeterRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(vec![]))
        }
        fn measured_seat_intervals(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<
            Output = Result<Vec<crate::domain::target::MeasuredSeatIntervalsRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(vec![]))
        }
        fn assignment(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Option<crate::domain::target::AssignmentRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(None))
        }
        fn assigned_price(
            &mut self,
            _p: &str,
            _m: &str,
        ) -> impl Future<Output = Result<Option<crate::domain::target::PriceRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(None))
        }
        fn approved_rating(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Option<ApprovedRatingRow>, Self::Error>> + Send {
            let rating = if self.retain_calls > 0 {
                self.approved_after_retain
                    .clone()
                    .or_else(|| self.approved_rating.clone())
            } else {
                self.approved_rating.clone()
            };
            std::future::ready(Ok(rating))
        }
        fn approved_invoice(
            &mut self,
            _i: &str,
        ) -> impl Future<
            Output = Result<Option<crate::domain::target::ApprovedInvoiceRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(None))
        }
        fn approved_statements(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Vec<crate::domain::target::StatementRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(vec![]))
        }
        fn rollout_eligibility(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            std::future::ready(Ok(self.rollout))
        }
        fn legacy_enrollment_overlap(
            &mut self,
            _h: &HoldingId,
            _s: i64,
            _e: i64,
        ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            std::future::ready(Ok(self.legacy))
        }
        fn month_invoices(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
            std::future::ready(Ok(self.month_invoiced))
        }
        fn payment_consent(
            &mut self,
            _h: &HoldingId,
        ) -> impl Future<
            Output = Result<Option<crate::domain::target::PaymentConsentRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(None))
        }
        fn rating_snapshot(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Option<crate::domain::target::SnapshotRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(None))
        }
        fn rating_meters(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Vec<crate::domain::target::MeterRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(vec![]))
        }
        fn provider_costs(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Vec<crate::domain::target::CostRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(vec![]))
        }
        fn provider_statements(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<Output = Result<Vec<crate::domain::target::StatementRow>, Self::Error>> + Send
        {
            std::future::ready(Ok(vec![]))
        }
        fn approved_extras(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<
            Output = Result<Vec<crate::domain::target::ApprovedExtrasRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(vec![]))
        }
        fn rating_seat_intervals(
            &mut self,
            _h: &HoldingId,
            _m: &str,
        ) -> impl Future<
            Output = Result<Vec<crate::domain::target::RatingSeatIntervalsRow>, Self::Error>,
        > + Send {
            std::future::ready(Ok(vec![]))
        }
    }

    impl ApproveTargetRepository for FakeRepo {
        fn license_entitled<'a>(
            &'a mut self,
            _actor: &'a BillingActor,
            _target: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.entitled) })
        }
        fn digest<'a>(&'a mut self, _v: &'a str) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(HASH.to_owned()) })
        }
        fn lock_holding<'a>(&'a mut self, _h: &'a HoldingId) -> BillingFuture<'a, (), Self::Error> {
            self.calls.push("lock_holding".into());
            Box::pin(async move { Ok(()) })
        }
        fn lock_command<'a>(&'a mut self, _k: &'a str) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn receipt<'a>(
            &'a mut self,
            _k: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.preset_receipt.clone()) })
        }
        fn holding_exists<'a>(
            &'a mut self,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.holding_exists) })
        }
        fn account_for_update<'a>(
            &'a mut self,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, Option<ApproveAccountSnapshot>, Self::Error> {
            Box::pin(async move { Ok(self.account.clone()) })
        }
        fn record_rating_run<'a>(
            &'a mut self,
            _d: &'a RateTargetDraft,
            _a: &'a BillingActor,
            _r: &'a str,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.calls.push("record_rating_run".into());
            Box::pin(async move { Ok(()) })
        }
        fn retain_rated_period<'a>(
            &'a mut self,
            _d: &'a RateTargetDraft,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.retain_calls += 1;
            Box::pin(async move { Ok(self.retain_rated) })
        }
        fn active_enrollment_for_advance<'a>(
            &'a mut self,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, Option<AdvanceEnrollment>, Self::Error> {
            Box::pin(async move { Ok(self.enrollment.clone()) })
        }
        fn latest_enrollment_period_end<'a>(
            &'a mut self,
            _e: &'a str,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(self.latest_end) })
        }
        fn record_scheduled_change<'a>(
            &'a mut self,
            change: ScheduledChange<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.scheduled.push(change.kind.to_owned());
            Box::pin(async move { Ok(true) })
        }
        fn end_enrollment<'a>(&'a mut self, e: &'a str) -> BillingFuture<'a, bool, Self::Error> {
            self.ended.push(e.to_owned());
            Box::pin(async move { Ok(true) })
        }
        fn activate_pending_plan<'a>(
            &'a mut self,
            e: &'a str,
            p: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.activated.push((e.to_owned(), p.to_owned()));
            Box::pin(async move { Ok(true) })
        }
        fn effective_plan<'a>(
            &'a mut self,
            p: &'a str,
            _m: &'a str,
        ) -> BillingFuture<'a, Option<AdvancePlan>, Self::Error> {
            Box::pin(async move { Ok(self.plans.get(p).cloned()) })
        }
        fn create_billing_period<'a>(
            &'a mut self,
            period: NewPeriod<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.created_periods.push((
                period.month.to_owned(),
                period.start,
                period.end,
                period.plan_revision,
                period.support_satang,
            ));
            Box::pin(async move { Ok(true) })
        }
        fn close_elapsed_periods<'a>(
            &'a mut self,
            _h: &'a HoldingId,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.closed += 1;
            Box::pin(async move { Ok(true) })
        }
        fn lock_target_snapshot<'a>(
            &'a mut self,
            _h: &'a HoldingId,
            _m: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            self.calls.push("lock_target_snapshot".into());
            Box::pin(async move { Ok(()) })
        }
        fn active_target_enrollment<'a>(
            &'a mut self,
            _h: &'a HoldingId,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(self.target_enrollment.clone()) })
        }
        fn enroll_target<'a>(
            &'a mut self,
            id: &'a str,
            _h: &'a HoldingId,
            _s: i64,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.calls.push("enroll_target".into());
            if self.enroll_sets_target {
                self.target_enrollment = Some(id.to_owned());
            }
            Box::pin(async move { Ok(true) })
        }
        fn target_period<'a>(
            &'a mut self,
            _e: &'a str,
            _m: &'a str,
        ) -> BillingFuture<'a, Option<TargetPeriodRow>, Self::Error> {
            Box::pin(async move { Ok(self.target_period_row.clone()) })
        }
        fn retain_customer<'a>(
            &'a mut self,
            _h: &'a HoldingId,
            c: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.retained_customer.push(c.to_owned());
            Box::pin(async move { Ok(true) })
        }
        fn insert_target_invoice<'a>(
            &'a mut self,
            invoice: InvoiceInsert<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.inserted_invoice = Some((
                invoice.id.to_owned(),
                invoice.total_satang,
                invoice.lines_json.to_owned(),
                invoice.period_id.to_owned(),
            ));
            Box::pin(async move { Ok(self.insert_invoice_ok) })
        }
        fn approve_target_rating<'a>(
            &'a mut self,
            _h: &'a HoldingId,
            _m: &'a str,
            _a: &'a str,
            _n: TimestampMillis,
            _r: &'a str,
            _i: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(self.approve_rating_ok) })
        }
        fn queue_target_issue<'a>(
            &'a mut self,
            id: &'a str,
            _h: &'a HoldingId,
            _i: &'a str,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.queued_issue = Some(id.to_owned());
            Box::pin(async move { Ok(true) })
        }
        fn increment_account_version<'a>(
            &'a mut self,
            _h: &'a HoldingId,
            expected: i64,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(Some(expected + 1)) })
        }
        fn insert_audit<'a>(
            &'a mut self,
            _e: &'a AuditEntry<'a>,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.calls.push("insert_audit".into());
            Box::pin(async move { Ok(true) })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            _k: &'a str,
            d: &'a str,
            r: &'a str,
            _n: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            self.stored_receipt = Some(ReceiptSnapshot {
                digest: d.to_owned(),
                result_json: r.to_owned(),
            });
            Box::pin(async move { Ok(true) })
        }
        fn serialized_receipt<'a>(
            &'a mut self,
            _k: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .stored_receipt
                    .clone()
                    .or_else(|| self.preset_receipt.clone()))
            })
        }
    }

    fn actor() -> BillingActor {
        BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: true,
            role: "platform_admin".into(),
            expires_at: None,
        }
    }

    fn command() -> ApproveTarget {
        ApproveTarget {
            key: CommandKey::new("billing:approve-target:1").unwrap(),
            expected_version: 2,
            reason: "Approve the sandbox month".into(),
            target_month: Some("2026-10".into()),
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_791_216_000_000)
    }

    fn period_view() -> TargetBillingPeriodView {
        let (start, _end) = month_bounds("2026-10").unwrap();
        let empty_category = OperatingCategory {
            status: "unavailable".into(),
            amount_satang: None,
        };
        TargetBillingPeriodView {
            holding_id: "h001".into(),
            month: "2026-10".into(),
            assignment: Some(PeriodAssignment {
                effective_month: "2026-10".into(),
                mode: "sandbox_invoice".into(),
                price_id: "price-1".into(),
                service_started_at: start,
            }),
            price: Some(TargetPriceView {
                id: "price-1".into(),
                effective_month: "2026-10".into(),
                base_monthly_satang: 100,
                included_original_bytes: 0,
                storage_satang_per_gb_month: 0,
                ai_markup_percent: Some(10),
                seat_terms_status: "defined".into(),
                included_seats: Some(0),
                seat_monthly_satang: Some(0),
                storage_allowance_mode: "fixed".into(),
                rating_enabled: true,
            }),
            measured_evidence: TargetMeasuredEvidence {
                snapshot: None,
                ai: MeasuredAi {
                    requests: None,
                    input_tokens: None,
                    output_tokens: None,
                    platform_succeeded: 0,
                    platform_verified: 0,
                    platform_pending: 0,
                    byok: 0,
                    failed: 0,
                    simulation: 0,
                    unknown: 0,
                    verified_provider_cost_satang: None,
                    chargeable_verified_provider_cost_satang: None,
                    total_provider_cost_satang: None,
                    sources: vec![],
                },
                storage: MeasuredStorage {
                    original_count: None,
                    active_bytes_at_end: None,
                    byte_milliseconds: None,
                    coverage: "unavailable".into(),
                },
                seats: MeasuredSeats {
                    distinct_users: None,
                    active_seat_milliseconds: None,
                    coverage: "unavailable".into(),
                    active_now: crate::domain::target::MeasuredActiveNow {
                        status: "unavailable".into(),
                        count: None,
                        as_of: None,
                    },
                },
                operating_costs: MeasuredOperatingCosts {
                    categories: OperatingCategories {
                        infrastructure: empty_category.clone(),
                        backup: empty_category.clone(),
                        stripe: empty_category.clone(),
                        support: empty_category,
                    },
                    total_verified_satang: None,
                },
            },
            completeness: PeriodCompleteness {
                ready: true,
                missing: vec![],
                meter_snapshot_id: Some("snap-1".into()),
            },
            approval: PeriodApproval {
                eligible: true,
                blockers: vec![],
            },
            lines: vec![TargetRatedLine {
                kind: "base".into(),
                description: "base".into(),
                amount_satang: Some(100),
                source_key: None,
                measured_quantity: None,
                verified_provider_cost_satang: None,
                evidence_id: None,
                statement_id: None,
                reconciliation_status: String::new(),
                provider: None,
                funding_source: None,
                request_status: None,
                provider_units: None,
            }],
            sources: vec![],
            statement_reconciliation: vec![],
            total_satang: Some(100),
            invoice: None,
            state: "ready".into(),
        }
    }

    async fn run_with<C: StripeCustomerPort>(
        repo: &mut FakeRepo,
        period: &TargetBillingPeriodView,
        acct: &ApproveAccountSnapshot,
        port: &mut C,
    ) -> Result<CommandReceipt, BusinessError>
    where
        FakeRepo: ApproveTargetRepository<Error = BusinessError>,
        BusinessError: From<C::Error>,
    {
        let cmd = command();
        approve_target_with_period(
            ApproveFacts {
                actor: &actor(),
                target: &HoldingId::new("h001").unwrap(),
                command: &cmd,
                validated: &cmd.validate().unwrap(),
                period,
                account: acct,
                request_hash: HASH,
                now: now(),
            },
            repo,
            port,
        )
        .await
    }

    async fn run_with_actor(
        repo: &mut FakeRepo,
        acting: &BillingActor,
        period: &TargetBillingPeriodView,
        acct: &ApproveAccountSnapshot,
    ) -> Result<CommandReceipt, BusinessError> {
        let cmd = command();
        let validated = cmd.validate().unwrap();
        let mut port = UnavailableStripeCustomer;
        approve_target_with_period(
            ApproveFacts {
                actor: acting,
                target: &HoldingId::new("h001").unwrap(),
                command: &cmd,
                validated: &validated,
                period,
                account: acct,
                request_hash: HASH,
                now: now(),
            },
            repo,
            &mut port,
        )
        .await
    }

    fn enrollment(plan: &str) -> AdvanceEnrollment {
        let (start, _end) = month_bounds("2026-10").unwrap();
        AdvanceEnrollment {
            id: "enroll-1".into(),
            plan_id: plan.into(),
            started_at: start,
            pending_plan: None,
            pending_end: false,
            effective_at: None,
        }
    }

    #[tokio::test]
    async fn advance_without_enrollment_returns_without_closing() {
        let mut repo = FakeRepo::default();
        advance_billing(
            &mut repo,
            &HoldingId::new("h001").unwrap(),
            now(),
            "advance-k",
        )
        .await
        .unwrap();
        assert_eq!(repo.closed, 0);
        assert!(repo.created_periods.is_empty());
    }

    #[tokio::test]
    async fn advance_creates_months_activates_pending_and_closes() {
        let (oct_start, oct_end) = month_bounds("2026-10").unwrap();
        let (_nov_start, nov_end) = month_bounds("2026-11").unwrap();
        let mut repo = FakeRepo::default();
        let mut e = enrollment("standard");
        e.pending_plan = Some("priority".into());
        e.effective_at = Some(oct_end);
        repo.enrollment = Some(e);
        repo.plans.insert(
            "standard".into(),
            AdvancePlan {
                id: "standard".into(),
                revision: 1,
                support_satang: 31_000,
            },
        );
        repo.plans.insert(
            "priority".into(),
            AdvancePlan {
                id: "priority".into(),
                revision: 3,
                support_satang: 62_000,
            },
        );
        // One millisecond into November: the retained `start <= now` loop
        // creates the October period under the old plan, activates the
        // pending plan at the November boundary, then also creates the
        // November period (its start is still <= now).
        advance_billing(
            &mut repo,
            &HoldingId::new("h001").unwrap(),
            TimestampMillis::new(oct_end + 1),
            "advance-k",
        )
        .await
        .unwrap();
        assert_eq!(repo.scheduled, vec!["plan-effective".to_string()]);
        assert_eq!(repo.activated, vec![("enroll-1".into(), "priority".into())]);
        assert_eq!(repo.created_periods.len(), 2);
        assert_eq!(repo.created_periods[0].0, "2026-10");
        assert_eq!(repo.created_periods[0].1, oct_start);
        assert_eq!(repo.created_periods[0].3, 1);
        assert_eq!(repo.created_periods[0].4, 31_000);
        assert_eq!(repo.created_periods[1].0, "2026-11");
        assert_eq!(repo.created_periods[1].1, oct_end);
        assert_eq!(repo.created_periods[1].3, 3);
        assert_eq!(repo.created_periods[1].4, 62_000);
        assert_eq!(repo.closed, 1);
        let _ = nov_end;
    }

    #[tokio::test]
    async fn advance_pending_end_records_breaks_and_still_closes() {
        let (oct_start, oct_end) = month_bounds("2026-10").unwrap();
        let mut repo = FakeRepo::default();
        let mut e = enrollment("standard");
        e.pending_end = true;
        e.effective_at = Some(oct_start + 1);
        repo.enrollment = Some(e);
        repo.latest_end = Some(oct_end);
        repo.plans.insert(
            "standard".into(),
            AdvancePlan {
                id: "standard".into(),
                revision: 1,
                support_satang: 31_000,
            },
        );
        advance_billing(
            &mut repo,
            &HoldingId::new("h001").unwrap(),
            TimestampMillis::new(oct_end + 86_400_000),
            "advance-k",
        )
        .await
        .unwrap();
        assert_eq!(repo.scheduled, vec!["hosted-ended".to_string()]);
        assert_eq!(repo.ended, vec!["enroll-1".to_string()]);
        assert!(repo.created_periods.is_empty());
        assert_eq!(repo.closed, 1);
    }

    #[tokio::test]
    async fn advance_missing_plan_and_latest_end_start() {
        let mut repo = FakeRepo {
            enrollment: Some(enrollment("standard")),
            ..Default::default()
        };
        let err = advance_billing(
            &mut repo,
            &HoldingId::new("h001").unwrap(),
            now(),
            "advance-k",
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "BILLING_PLAN_MISSING");
        assert!(repo.created_periods.is_empty());
        assert_eq!(repo.closed, 0);
        // With a latest period end, creation starts there, not at started_at.
        let (oct_start, oct_end) = month_bounds("2026-10").unwrap();
        let mut repo = FakeRepo {
            enrollment: Some(enrollment("standard")),
            latest_end: Some(oct_end),
            ..Default::default()
        };
        repo.plans.insert(
            "standard".into(),
            AdvancePlan {
                id: "standard".into(),
                revision: 2,
                support_satang: 30_000,
            },
        );
        advance_billing(
            &mut repo,
            &HoldingId::new("h001").unwrap(),
            TimestampMillis::new(oct_end + 1),
            "advance-k",
        )
        .await
        .unwrap();
        assert_eq!(repo.created_periods.len(), 1);
        assert_eq!(repo.created_periods[0].1, oct_end);
        assert_eq!(repo.created_periods[0].0, "2026-11");
        assert!(oct_start < oct_end);
    }

    #[tokio::test]
    async fn approve_happy_existing_customer_never_calls_port() {
        let mut repo = happy_repo();
        let mut port = RecordingPort {
            customer: "cus-minted".into(),
            calls: 0,
        };
        let result = run_with(
            &mut repo,
            &period_view(),
            &account(Some("cus-existing")),
            &mut port,
        )
        .await
        .unwrap();
        assert_eq!(result.result_json, "{\"ok\":true}");
        assert_eq!(port.calls, 0);
        assert!(repo.retained_customer.is_empty());
        let (invoice_id, total, lines_json, period_id) = repo.inserted_invoice.clone().unwrap();
        assert_eq!(
            invoice_id,
            "approve-target-invoice-billing:approve-target:1"
        );
        assert_eq!(total, 100);
        assert_eq!(period_id, "period-1");
        assert!(lines_json.contains("\"amount\":100"), "{lines_json}");
        assert_eq!(
            repo.queued_issue.as_deref(),
            Some("issue-approve-target-invoice-billing:approve-target:1")
        );
        assert!(repo.calls.iter().any(|c| c == "insert_audit"));
    }

    #[tokio::test]
    async fn approve_mint_port_retains_customer_and_enrolls_when_absent() {
        let mut repo = happy_repo();
        repo.target_enrollment = None;
        repo.enroll_sets_target = true;
        let mut port = RecordingPort {
            customer: "cus-minted".into(),
            calls: 0,
        };
        run_with(&mut repo, &period_view(), &account(None), &mut port)
            .await
            .unwrap();
        assert_eq!(port.calls, 1);
        assert_eq!(repo.retained_customer, vec!["cus-minted".to_string()]);
        assert!(repo.calls.iter().any(|c| c == "enroll_target"));
        assert!(repo.inserted_invoice.is_some());
    }

    #[tokio::test]
    async fn approve_unavailable_customer_port_blocks_before_invoice() {
        let mut repo = happy_repo();
        let mut port = UnavailableStripeCustomer;
        let err = run_with(&mut repo, &period_view(), &account(None), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "STRIPE_CUSTOMER_PORT_UNAVAILABLE");
        assert!(repo.inserted_invoice.is_none());
        assert!(repo.retained_customer.is_empty());
    }

    #[tokio::test]
    async fn approve_gates_shadow_rollout_incomplete_and_issued() {
        // Shadow mode.
        let mut repo = happy_repo();
        let mut period = period_view();
        period.assignment.as_mut().unwrap().mode = "shadow".into();
        let mut port = UnavailableStripeCustomer;
        let err = run_with(&mut repo, &period, &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_SHADOW_ONLY");
        // Rollout not ready.
        let mut repo = happy_repo();
        repo.rollout = false;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_ROLLOUT_NOT_READY");
        // Incomplete names the missing inputs.
        let mut repo = happy_repo();
        let mut period = period_view();
        period.completeness.ready = false;
        period.completeness.missing = vec!["seats".into(), "ai".into()];
        period.total_satang = None;
        let err = run_with(&mut repo, &period, &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_PERIOD_INCOMPLETE");
        assert_eq!(err.message, "Hold the entire invoice: seats, ai.");
        // Already invoiced in the calculated period.
        let mut repo = happy_repo();
        let mut period = period_view();
        period.invoice = Some(crate::domain::target::PeriodInvoice {
            id: "inv-1".into(),
            total_satang: 100,
            status: "open".into(),
            stripe_id: None,
        });
        let err = run_with(&mut repo, &period, &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_ISSUED");
        // Already approved in the rated-period table.
        let mut repo = happy_repo();
        repo.approved_rating = Some(ApprovedRatingRow {
            state: "approved".into(),
            missing_json: "[]".into(),
            lines_json: "[]".into(),
            total_satang: "100".into(),
            meter_snapshot_id: "snap-1".into(),
            invoice_id: Some("inv-1".into()),
        });
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_ISSUED");
        // Sandbox assignment without a price cannot be rated.
        let mut repo = happy_repo();
        let mut period = period_view();
        period.price = None;
        let err = run_with(&mut repo, &period, &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_ASSIGNMENT_REQUIRED");
    }

    #[tokio::test]
    async fn approve_gates_after_rating_freeze() {
        let mut port = UnavailableStripeCustomer;
        // Legacy enrollment overlap (rating already recorded, as retained).
        let mut repo = happy_repo();
        repo.legacy = true;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "LEGACY_ENROLLMENT_ACTIVE");
        assert!(repo.calls.iter().any(|c| c == "record_rating_run"));
        assert!(repo.inserted_invoice.is_none());
        // Month already invoiced.
        let mut repo = happy_repo();
        repo.month_invoiced = true;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "MONTH_ALREADY_INVOICED");
        // Target period missing or unclosed.
        let mut repo = happy_repo();
        repo.target_period_row = None;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_PERIOD_MISSING");
        let mut repo = happy_repo();
        repo.target_period_row = Some(TargetPeriodRow {
            id: "p".into(),
            closed_at: None,
        });
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "TARGET_PERIOD_MISSING");
        // Auto-pay without saved consent.
        let mut repo = happy_repo();
        let mut acct = account(Some("cus"));
        acct.payment_mode = "auto".into();
        let err = run_with(&mut repo, &period_view(), &acct, &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "CONSENT_REQUIRED");
        // Rating approval updating zero rows is the already-issued race.
        let mut repo = happy_repo();
        repo.approve_rating_ok = false;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_ISSUED");
        // Retain refusing (period approved concurrently) is already-issued.
        let mut repo = happy_repo();
        repo.retain_rated = false;
        let err = run_with(&mut repo, &period_view(), &account(Some("cus")), &mut port)
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_ISSUED");
        assert!(repo.inserted_invoice.is_none());
    }

    #[tokio::test]
    async fn execute_prelude_gate_version_and_replay() {
        let target = HoldingId::new("h001").unwrap();
        // Holding-owner actor is forbidden for this platform-admin action.
        let mut repo = happy_repo();
        let mut owner = actor();
        owner.platform = false;
        owner.role = "holding_owner".into();
        let mut port = UnavailableStripeCustomer;
        let err = execute_approve_target(&owner, &target, &command(), &mut repo, &mut port, now())
            .await
            .unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
        // Account version mismatch.
        let mut repo = happy_repo();
        repo.account = Some(ApproveAccountSnapshot {
            version: 9,
            ..account(Some("cus"))
        });
        let err =
            execute_approve_target(&actor(), &target, &command(), &mut repo, &mut port, now())
                .await
                .unwrap_err();
        assert_eq!(err.code, "VERSION_CONFLICT");
        // Matching receipt replays without reaching the account read.
        let mut repo = happy_repo();
        repo.preset_receipt = Some(ReceiptSnapshot {
            digest: HASH.into(),
            result_json: "{\"ok\":true}".into(),
        });
        let receipt =
            execute_approve_target(&actor(), &target, &command(), &mut repo, &mut port, now())
                .await
                .unwrap();
        assert_eq!(receipt.digest, HASH);
        assert!(!repo.calls.iter().any(|c| c == "lock_target_snapshot"));
        // Conflicting receipt digest for the same key.
        let mut repo = happy_repo();
        repo.preset_receipt = Some(ReceiptSnapshot {
            digest: "b".repeat(64),
            result_json: "{\"ok\":true}".into(),
        });
        let err =
            execute_approve_target(&actor(), &target, &command(), &mut repo, &mut port, now())
                .await
                .unwrap_err();
        assert_eq!(err.code, "KEY_CONFLICT");
    }

    #[tokio::test]
    async fn approve_with_period_rejects_unverified_and_stale_facts_before_charging() {
        let mut owner = actor();
        owner.platform = false;
        owner.role = "holding_owner".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &owner, &period_view(), &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
        assert!(repo.inserted_invoice.is_none());
        assert!(repo.queued_issue.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut auditor = actor();
        auditor.role = "platform_auditor".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &auditor, &period_view(), &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
        assert!(repo.inserted_invoice.is_none());

        let mut expired = actor();
        expired.expires_at = Some(now().get());
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &expired, &period_view(), &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "WORK_CONTEXT_CHANGED");
        assert!(repo.inserted_invoice.is_none());

        let mut repo = happy_repo();
        repo.entitled = false;
        let err = run_with_actor(&mut repo, &actor(), &period_view(), &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "LICENSE_REQUIRED");
        assert!(repo.inserted_invoice.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut stale_account = account(Some("cus"));
        stale_account.version = 9;
        let mut repo = happy_repo();
        let err = run_with_actor(
            &mut repo,
            &actor(),
            &period_view(),
            &stale_account,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VERSION_CONFLICT");
        assert!(repo.inserted_invoice.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut wrong_holding = period_view();
        wrong_holding.holding_id = "h002".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &actor(), &wrong_holding, &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_SOURCE_INVALID");
        assert!(repo.inserted_invoice.is_none());
        assert!(repo.queued_issue.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut wrong_month = period_view();
        wrong_month.month = "2026-11".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &actor(), &wrong_month, &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_SOURCE_INVALID");
        assert!(repo.inserted_invoice.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));
    }

    #[tokio::test]
    async fn creatorless_denied_rating_approval() {
        let target = HoldingId::new("h001").unwrap();
        let mut repo = happy_repo();
        repo.entitled = false;
        let mut port = UnavailableStripeCustomer;
        let err = execute_approve_target(&actor(), &target, &command(), &mut repo, &mut port, now())
            .await
            .unwrap_err();
        assert_eq!(err.kind, FailureKind::Forbidden);
        assert_eq!(err.code, "LICENSE_REQUIRED");
        assert!(!repo
            .calls
            .iter()
            .any(|call| call == "lock_holding" || call == "lock_target_snapshot"));
        assert!(repo.inserted_invoice.is_none());
    }

    #[tokio::test]
    async fn approve_rejects_missing_snapshot_and_foreign_price_version_before_freeze() {
        let mut missing_snapshot = period_view();
        missing_snapshot.completeness.meter_snapshot_id = None;
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &actor(), &missing_snapshot, &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_SOURCE_INVALID");
        assert!(repo.inserted_invoice.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut foreign_price = period_view();
        foreign_price.assignment.as_mut().unwrap().price_id = "price-2".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &actor(), &foreign_price, &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_SOURCE_INVALID");
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));

        let mut newer_price = period_view();
        newer_price.price.as_mut().unwrap().effective_month = "2026-11".into();
        let mut repo = happy_repo();
        let err = run_with_actor(&mut repo, &actor(), &newer_price, &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_SOURCE_INVALID");
        assert!(repo.inserted_invoice.is_none());
        assert!(!repo.calls.iter().any(|c| c == "record_rating_run"));
    }

    #[tokio::test]
    async fn approve_aborts_when_newer_draft_approved_after_retain() {
        let mut repo = happy_repo();
        repo.approved_after_retain = Some(ApprovedRatingRow {
            state: "approved".into(),
            missing_json: "[]".into(),
            lines_json: "[]".into(),
            total_satang: "100".into(),
            meter_snapshot_id: "snap-2".into(),
            invoice_id: Some("inv-2".into()),
        });
        let err = run_with_actor(&mut repo, &actor(), &period_view(), &account(Some("cus")))
            .await
            .unwrap_err();
        assert_eq!(err.code, "ALREADY_ISSUED");
        assert!(repo.inserted_invoice.is_none());
        assert!(repo.queued_issue.is_none());
    }
}
