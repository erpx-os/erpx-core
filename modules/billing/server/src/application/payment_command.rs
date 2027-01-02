//! Native Billing Stripe link and payment-mode use case.
//!
//! Mirrors the retained TypeScript command order inside the caller's
//! serializable Control transaction: digest/locks/receipt replay,
//! holding check, account ensure + version CAS, the pre-command
//! `advanceBilling`, the Stripe customer step (mint only when the
//! account has none), then the one link or payment-mode branch, then
//! version bump, audit and receipt.
//!
//! Neither provider step is faked here. The customer mint goes through
//! the existing [`StripeCustomerPort`]; session links, the first saved
//! card, the customer default update and the invoice pause go through
//! [`StripePaymentPort`]. Both default ports fail closed
//! (`STRIPE_CUSTOMER_PORT_UNAVAILABLE` /
//! `STRIPE_PAYMENT_PORT_UNAVAILABLE`).
use super::BillingFuture;
use super::approve_target::StripeCustomerPort;
use super::enroll::{BillingEnrollRepository, advance_billing};
use crate::domain::actor::BillingActor;
use crate::domain::command::{
    CommandReceipt, account_required, holding_not_found, idempotency_conflict, js_trim,
    readback_invalid, source_invalid, valid_hash, version_conflict,
};
use crate::domain::payment_command::{
    PaymentCommand, StripeCardCandidate, ValidatedPaymentCommand, card_required, parse_result,
    result_json, stripe_payment_unavailable, validate_consented_card, validate_stripe_url,
};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};

/// One open automatic invoice the manual branch pauses.
#[derive(Clone, Debug)]
pub struct OpenInvoiceSnapshot {
    pub id: String,
    pub stripe_id: String,
}

#[derive(Clone, Copy, Debug)]
pub struct PaymentFacts<'a> {
    pub actor: &'a BillingActor,
    pub target: &'a HoldingId,
    pub command: &'a PaymentCommand,
    pub return_url: &'a str,
    pub now: TimestampMillis,
}

/// Composition-provided Stripe payment operations. The native Billing
/// owner has no Stripe client; these ports are the only provider path
/// and must never return invented ids or links. A composition port
/// must project exactly the retained calls:
/// portal = `billing_portal/sessions` `{customer, return_url}`;
/// setup = `checkout/sessions` setup mode with `thb`, card, both
/// return URLs and `setup_intent_data[metadata][holding_id]`;
/// first card = `payment_methods?customer&type=card&limit=1` first
/// item; set default = `customers/{id}` with
/// `invoice_settings[default_payment_method]`; pause =
/// `invoices/{id}` with `auto_advance=false`. Session ports return
/// the raw `url` value (`None` when the Stripe object carries no
/// string `url`, the retained omitted-link case); the domain owns
/// the host allow-list judgement.
pub trait StripePaymentPort: Send {
    type Error: From<BusinessError> + Send;

    fn create_portal_session<'a>(
        &'a mut self,
        customer_id: &'a str,
        return_url: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;

    fn create_setup_session<'a>(
        &'a mut self,
        customer_id: &'a str,
        return_url: &'a str,
        holding: &'a HoldingId,
        key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error>;

    fn first_card_payment_method<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> BillingFuture<'a, Option<StripeCardCandidate>, Self::Error>;

    fn set_default_payment_method<'a>(
        &'a mut self,
        customer_id: &'a str,
        card_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;

    fn pause_invoice_auto_advance<'a>(
        &'a mut self,
        invoice_stripe_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error>;
}

/// Fail-closed default: no Stripe payment port is configured.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableStripePayment;

impl StripePaymentPort for UnavailableStripePayment {
    type Error = BusinessError;

    fn create_portal_session<'a>(
        &'a mut self,
        _customer_id: &'a str,
        _return_url: &'a str,
        _key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move { Err(stripe_payment_unavailable()) })
    }

    fn create_setup_session<'a>(
        &'a mut self,
        _customer_id: &'a str,
        _return_url: &'a str,
        _holding: &'a HoldingId,
        _key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move { Err(stripe_payment_unavailable()) })
    }

    fn first_card_payment_method<'a>(
        &'a mut self,
        _customer_id: &'a str,
    ) -> BillingFuture<'a, Option<StripeCardCandidate>, Self::Error> {
        Box::pin(async move { Err(stripe_payment_unavailable()) })
    }

    fn set_default_payment_method<'a>(
        &'a mut self,
        _customer_id: &'a str,
        _card_id: &'a str,
        _key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(stripe_payment_unavailable()) })
    }

    fn pause_invoice_auto_advance<'a>(
        &'a mut self,
        _invoice_stripe_id: &'a str,
        _key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move { Err(stripe_payment_unavailable()) })
    }
}

/// The Control repository: every `enroll` step (digest, locks,
/// receipt, account ensure/CAS, the advance loop, customer retention,
/// version bump, audit, receipt) plus the payment-mode writes.
pub trait BillingPaymentCommandRepository: BillingEnrollRepository {
    fn retain_consented_card<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        card_json: &'a str,
        now: TimestampMillis,
        actor_user_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn automatic_open_invoices<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Vec<OpenInvoiceSnapshot>, Self::Error>;

    fn queue_manual_invoice<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        invoice_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn withdraw_consent<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error>;

    fn set_payment_mode<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        mode: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error>;
}

async fn finish<R: BillingPaymentCommandRepository>(
    repository: &mut R,
    actor: &BillingActor,
    target: &HoldingId,
    command: &PaymentCommand,
    url: Option<&str>,
    request_hash: &str,
    now: TimestampMillis,
) -> Result<CommandReceipt, R::Error> {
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
            &super::cost::AuditEntry {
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
    let result = result_json(url);
    if !repository
        .insert_receipt(command.key().as_str(), request_hash, &result, now)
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
    parse_result(&receipt.result_json).map_err(R::Error::from)?;
    Ok(CommandReceipt {
        digest: receipt.digest,
        result_json: receipt.result_json,
    })
}

pub async fn execute_payment_command<R, C, P>(
    facts: PaymentFacts<'_>,
    repository: &mut R,
    customer_port: &mut C,
    payment_port: &mut P,
) -> Result<CommandReceipt, R::Error>
where
    R: BillingPaymentCommandRepository,
    C: StripeCustomerPort,
    P: StripePaymentPort,
    R::Error: From<C::Error> + From<P::Error>,
{
    let PaymentFacts {
        actor,
        target,
        command,
        return_url,
        now,
    } = facts;
    actor.require_payment_command(target, now)?;
    let validated = command.validate()?;
    let identity = command.identity(actor, target);
    let request_hash = repository.digest(&identity).await?;
    if !valid_hash(&request_hash) {
        return Err(source_invalid().into());
    }
    repository.lock_holding(target).await?;
    repository.lock_command(command.key().as_str()).await?;
    if let Some(receipt) = repository.receipt(command.key().as_str()).await? {
        if receipt.digest != request_hash {
            return Err(idempotency_conflict().into());
        }
        parse_result(&receipt.result_json).map_err(R::Error::from)?;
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
    if account.version != command.expected_version() {
        return Err(version_conflict().into());
    }
    let seed = format!("advance-{}", command.key().as_str());
    advance_billing(repository, target, now, &seed).await?;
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
    let url = match validated {
        ValidatedPaymentCommand::Link => {
            let link_key = format!("erpx-billing-link-{request_hash}");
            let raw = match command {
                PaymentCommand::Setup(_) => {
                    payment_port
                        .create_setup_session(&customer_id, return_url, target, &link_key)
                        .await?
                }
                _ => {
                    payment_port
                        .create_portal_session(&customer_id, return_url, &link_key)
                        .await?
                }
            };
            validate_stripe_url(raw).map_err(R::Error::from)?
        }
        ValidatedPaymentCommand::Auto => {
            let candidate = payment_port
                .first_card_payment_method(&customer_id)
                .await?
                .ok_or_else(card_required)?;
            // The retained command set the Stripe default before its
            // zod detail parse; validating first keeps a malformed
            // provider card from producing a provider side effect
            // whose owner write then rolls back.
            let consented = validate_consented_card(&candidate).map_err(R::Error::from)?;
            let card_key = format!("erpx-billing-card-{request_hash}");
            payment_port
                .set_default_payment_method(&customer_id, &consented.id, &card_key)
                .await?;
            repository
                .retain_consented_card(target, &consented.card_json(), now, actor.user_id.as_str())
                .await?;
            repository.set_payment_mode(target, "auto").await?;
            None
        }
        ValidatedPaymentCommand::Manual => {
            let invoices = repository.automatic_open_invoices(target).await?;
            for invoice in &invoices {
                let stop_key = format!("erpx-stop-auto-{request_hash}-{}", invoice.id);
                payment_port
                    .pause_invoice_auto_advance(&invoice.stripe_id, &stop_key)
                    .await?;
                let manual_id = format!("manual-{}-{}", invoice.id, command.key().as_str());
                repository
                    .queue_manual_invoice(&manual_id, target, &invoice.id, now)
                    .await?;
            }
            repository.withdraw_consent(target).await?;
            repository.set_payment_mode(target, "manual").await?;
            None
        }
    };
    finish(
        repository,
        actor,
        target,
        command,
        url.as_deref(),
        &request_hash,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::super::approve_target::{NewPeriod, ScheduledChange, UnavailableStripeCustomer};
    use super::super::cost::{AuditEntry, ReceiptSnapshot};
    use super::super::enroll::EnrollAccountSnapshot;
    use super::*;
    use crate::domain::approve_target::{AdvanceEnrollment, AdvancePlan};
    use crate::domain::payment_command::{
        PaymentMode, Portal, ResolveLegacy, Setup, StripeCardCandidate,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CommandKey, UserId};
    use std::future::Future;

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const RETURN_URL: &str = "https://acme.example.test/holdings/acme/settings?section=usage";

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn holding() -> HoldingId {
        HoldingId::new("h001").unwrap()
    }

    fn owner() -> BillingActor {
        BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: Some(holding()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        }
    }

    fn platform_admin() -> BillingActor {
        BillingActor {
            holding_id: None,
            platform: true,
            role: "platform_admin".into(),
            ..owner()
        }
    }

    fn now() -> TimestampMillis {
        TimestampMillis::new(1_800_000_000_000)
    }

    fn key() -> CommandKey {
        CommandKey::new("billing:pay:0001").unwrap()
    }

    #[derive(Default)]
    struct FakeRepo {
        calls: Vec<String>,
        account: Option<EnrollAccountSnapshot>,
        preset_receipt: Option<ReceiptSnapshot>,
        stored_receipt: Option<ReceiptSnapshot>,
        open_invoices: Vec<OpenInvoiceSnapshot>,
    }

    fn repo() -> FakeRepo {
        FakeRepo {
            account: Some(EnrollAccountSnapshot {
                version: 2,
                customer_id: Some("cus_123".into()),
            }),
            ..FakeRepo::default()
        }
    }

    impl BillingEnrollRepository for FakeRepo {
        type Error = BusinessError;

        fn digest<'a>(&'a mut self, _value: &'a str) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move {
                self.calls.push("digest".into());
                Ok(HASH.into())
            })
        }
        fn lock_holding<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("lock-holding".into());
                Ok(())
            })
        }
        fn lock_command<'a>(&'a mut self, _key: &'a str) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("lock-command".into());
                Ok(())
            })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
            Box::pin(async move {
                self.calls.push("receipt".into());
                Ok(self.preset_receipt.clone())
            })
        }
        fn holding_exists<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push("exists".into());
                Ok(true)
            })
        }
        fn ensure_account<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push("ensure".into());
                Ok(())
            })
        }
        fn account_for_update<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<EnrollAccountSnapshot>, Self::Error> {
            Box::pin(async move {
                self.calls.push("account".into());
                Ok(self.account.clone())
            })
        }
        fn active_enrollment_for_advance<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<AdvanceEnrollment>, Self::Error> {
            Box::pin(async move {
                self.calls.push("advance".into());
                Ok(None)
            })
        }
        fn latest_enrollment_period_end<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn record_scheduled_change<'a>(
            &'a mut self,
            _change: ScheduledChange<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn end_enrollment<'a>(&'a mut self, _id: &'a str) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn activate_pending_plan<'a>(
            &'a mut self,
            _id: &'a str,
            _plan: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn effective_plan<'a>(
            &'a mut self,
            _plan: &'a str,
            _month: &'a str,
        ) -> BillingFuture<'a, Option<AdvancePlan>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn create_billing_period<'a>(
            &'a mut self,
            _period: NewPeriod<'a>,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn close_elapsed_periods<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn active_enrollment<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
        fn retain_customer<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            customer: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("retain-customer:{customer}"));
                Ok(true)
            })
        }
        fn enroll<'a>(
            &'a mut self,
            _id: &'a str,
            _holding: &'a HoldingId,
            _plan: &'a str,
            _started: i64,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move { Ok(true) })
        }
        fn increment_account_version<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            expected: i64,
        ) -> BillingFuture<'a, Option<i64>, Self::Error> {
            Box::pin(async move {
                self.calls.push("increment".into());
                Ok(Some(expected + 1))
            })
        }
        fn insert_audit<'a>(
            &'a mut self,
            entry: &'a AuditEntry<'a>,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("audit:{}", entry.action));
                Ok(true)
            })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            _key: &'a str,
            digest: &'a str,
            result: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("receipt-insert:{result}"));
                self.stored_receipt = Some(ReceiptSnapshot {
                    digest: digest.into(),
                    result_json: result.into(),
                });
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

    impl BillingPaymentCommandRepository for FakeRepo {
        fn retain_consented_card<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            card_json: &'a str,
            _now: TimestampMillis,
            _actor: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("retain-card:{card_json}"));
                Ok(true)
            })
        }
        fn automatic_open_invoices<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, Vec<OpenInvoiceSnapshot>, Self::Error> {
            Box::pin(async move {
                self.calls.push("open-invoices".into());
                Ok(self.open_invoices.clone())
            })
        }
        fn queue_manual_invoice<'a>(
            &'a mut self,
            id: &'a str,
            _holding: &'a HoldingId,
            invoice: &'a str,
            _now: TimestampMillis,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("queue-manual:{id}:{invoice}"));
                Ok(true)
            })
        }
        fn withdraw_consent<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push("withdraw".into());
                Ok(true)
            })
        }
        fn set_payment_mode<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            mode: &'a str,
        ) -> BillingFuture<'a, bool, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("set-mode:{mode}"));
                Ok(true)
            })
        }
    }

    #[derive(Default)]
    struct FakeCustomer {
        calls: Vec<String>,
        minted: String,
    }

    impl StripeCustomerPort for FakeCustomer {
        type Error = BusinessError;

        fn ensure_customer<'a>(
            &'a mut self,
            _holding: &'a HoldingId,
            _actor: &'a BillingActor,
        ) -> BillingFuture<'a, String, Self::Error> {
            Box::pin(async move {
                self.calls.push("mint".into());
                Ok(self.minted.clone())
            })
        }
    }

    #[derive(Default)]
    struct FakePayment {
        calls: Vec<String>,
        portal_url: Option<String>,
        setup_url: Option<String>,
        card: Option<StripeCardCandidate>,
        portal_failures: usize,
    }

    impl StripePaymentPort for FakePayment {
        type Error = BusinessError;

        fn create_portal_session<'a>(
            &'a mut self,
            customer: &'a str,
            return_url: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move {
                self.calls
                    .push(format!("portal:{customer}:{return_url}:{key}"));
                if self.portal_failures > 0 {
                    self.portal_failures -= 1;
                    return Err(stripe_payment_unavailable());
                }
                Ok(self.portal_url.clone())
            })
        }
        fn create_setup_session<'a>(
            &'a mut self,
            customer: &'a str,
            return_url: &'a str,
            _holding: &'a HoldingId,
            key: &'a str,
        ) -> BillingFuture<'a, Option<String>, Self::Error> {
            Box::pin(async move {
                self.calls
                    .push(format!("setup:{customer}:{return_url}:{key}"));
                Ok(self.setup_url.clone())
            })
        }
        fn first_card_payment_method<'a>(
            &'a mut self,
            customer: &'a str,
        ) -> BillingFuture<'a, Option<StripeCardCandidate>, Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("first-card:{customer}"));
                Ok(self.card.clone())
            })
        }
        fn set_default_payment_method<'a>(
            &'a mut self,
            customer: &'a str,
            card: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls
                    .push(format!("set-default:{customer}:{card}:{key}"));
                Ok(())
            })
        }
        fn pause_invoice_auto_advance<'a>(
            &'a mut self,
            invoice: &'a str,
            key: &'a str,
        ) -> BillingFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.calls.push(format!("pause:{invoice}:{key}"));
                Ok(())
            })
        }
    }

    fn card_candidate() -> StripeCardCandidate {
        StripeCardCandidate {
            id: "pm_123".into(),
            livemode: Some(false),
            brand: Some("visa".into()),
            last4: Some("4242".into()),
            exp_month: Some(12),
            exp_year: Some(2030),
        }
    }

    fn portal_command() -> PaymentCommand {
        PaymentCommand::Portal(Portal {
            key: key(),
            expected_version: 2,
            reason: "Open the billing portal".into(),
        })
    }

    fn execute(
        actor: &BillingActor,
        command: &PaymentCommand,
        repository: &mut FakeRepo,
        customer: &mut FakeCustomer,
        payment: &mut FakePayment,
    ) -> Result<CommandReceipt, BusinessError> {
        block_on(execute_payment_command(
            PaymentFacts {
                actor,
                target: &holding(),
                command,
                return_url: RETURN_URL,
                now: now(),
            },
            repository,
            customer,
            payment,
        ))
    }

    #[test]
    fn portal_with_customer_returns_the_link_and_receipt() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            portal_url: Some("https://billing.stripe.com/p/session/test_1".into()),
            ..FakePayment::default()
        };
        let receipt = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(
            receipt.result_json,
            r#"{"ok":true,"url":"https://billing.stripe.com/p/session/test_1"}"#
        );
        assert!(customer.calls.is_empty(), "{:?}", customer.calls);
        assert_eq!(
            payment.calls,
            [format!("portal:cus_123:{RETURN_URL}:erpx-billing-link-{HASH}")]
        );
        assert!(repository.calls.contains(&"advance".to_string()));
        assert!(repository.calls.contains(&"audit:portal".to_string()));
        assert!(repository.calls.contains(&"increment".to_string()));
    }

    #[test]
    fn portal_mints_a_missing_customer_once() {
        let mut repository = repo();
        repository.account.as_mut().unwrap().customer_id = None;
        let mut customer = FakeCustomer {
            calls: vec![],
            minted: "cus_new".into(),
        };
        let mut payment = FakePayment {
            portal_url: Some("https://billing.stripe.com/p/session/test_2".into()),
            ..FakePayment::default()
        };
        execute(
            &platform_admin(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(customer.calls, ["mint"]);
        assert!(
            repository
                .calls
                .contains(&"retain-customer:cus_new".to_string())
        );
        assert_eq!(
            payment.calls[0],
            format!("portal:cus_new:{RETURN_URL}:erpx-billing-link-{HASH}")
        );
    }

    #[test]
    fn setup_and_resolve_legacy_use_their_retained_branches() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            setup_url: Some("https://checkout.stripe.com/c/pay/cs_1".into()),
            ..FakePayment::default()
        };
        let setup = PaymentCommand::Setup(Setup {
            key: key(),
            expected_version: 2,
            reason: "Save a test card".into(),
        });
        let receipt = execute(
            &owner(),
            &setup,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert!(
            receipt.result_json.contains("checkout.stripe.com"),
            "{}",
            receipt.result_json
        );
        assert!(
            payment.calls[0].starts_with("setup:cus_123:"),
            "{:?}",
            payment.calls
        );

        let mut repository = repo();
        let mut payment = FakePayment {
            portal_url: Some("https://billing.stripe.com/p/session/legacy".into()),
            ..FakePayment::default()
        };
        let legacy = PaymentCommand::ResolveLegacy(ResolveLegacy {
            key: key(),
            expected_version: 2,
            reason: "Review the legacy subscription".into(),
        });
        let receipt = execute(
            &owner(),
            &legacy,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert!(
            receipt.result_json.contains("billing.stripe.com"),
            "{}",
            receipt.result_json
        );
        assert!(
            repository
                .calls
                .contains(&"audit:resolve-legacy".to_string())
        );
    }

    #[test]
    fn payment_mode_auto_retains_the_consented_card() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            card: Some(card_candidate()),
            ..FakePayment::default()
        };
        let command = PaymentCommand::PaymentMode(PaymentMode {
            key: key(),
            expected_version: 2,
            reason: "Switch to automatic payment".into(),
            payment_mode: Some("auto".into()),
            consent: Some(true),
        });
        let receipt = execute(
            &owner(),
            &command,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(receipt.result_json, r#"{"ok":true}"#);
        assert_eq!(
            payment.calls,
            [
                "first-card:cus_123".to_string(),
                format!("set-default:cus_123:pm_123:erpx-billing-card-{HASH}"),
            ]
        );
        assert!(
            repository
                .calls
                .iter()
                .any(|call| { call.starts_with(r#"retain-card:{"id":"pm_123""#) }),
            "{:?}",
            repository.calls
        );
        assert!(repository.calls.contains(&"set-mode:auto".to_string()));
    }

    #[test]
    fn payment_mode_auto_without_a_card_fails_closed() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let command = PaymentCommand::PaymentMode(PaymentMode {
            key: key(),
            expected_version: 2,
            reason: "Switch to automatic payment".into(),
            payment_mode: Some("auto".into()),
            consent: Some(true),
        });
        let error = execute(
            &owner(),
            &command,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "CARD_REQUIRED");
        assert!(!repository.calls.contains(&"set-mode:auto".to_string()));
        assert!(!repository.calls.contains(&"increment".to_string()));
    }

    #[test]
    fn payment_mode_manual_pauses_queues_and_withdraws() {
        let mut repository = repo();
        repository.open_invoices = vec![
            OpenInvoiceSnapshot {
                id: "inv_1".into(),
                stripe_id: "in_1".into(),
            },
            OpenInvoiceSnapshot {
                id: "inv_2".into(),
                stripe_id: "in_2".into(),
            },
        ];
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let command = PaymentCommand::PaymentMode(PaymentMode {
            key: key(),
            expected_version: 2,
            reason: "Switch to manual payment".into(),
            payment_mode: Some("manual".into()),
            consent: None,
        });
        let receipt = execute(
            &owner(),
            &command,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(receipt.result_json, r#"{"ok":true}"#);
        assert_eq!(
            payment.calls,
            [
                format!("pause:in_1:erpx-stop-auto-{HASH}-inv_1"),
                format!("pause:in_2:erpx-stop-auto-{HASH}-inv_2"),
            ]
        );
        assert!(
            repository
                .calls
                .contains(&"queue-manual:manual-inv_1-billing:pay:0001:inv_1".to_string())
        );
        assert!(
            repository
                .calls
                .contains(&"queue-manual:manual-inv_2-billing:pay:0001:inv_2".to_string())
        );
        assert!(repository.calls.contains(&"withdraw".to_string()));
        assert!(repository.calls.contains(&"set-mode:manual".to_string()));
    }

    #[test]
    fn receipt_replay_returns_the_stored_link_without_provider_calls() {
        let mut repository = repo();
        repository.preset_receipt = Some(ReceiptSnapshot {
            digest: HASH.into(),
            result_json: r#"{"ok":true,"url":"https://billing.stripe.com/p/session/stored"}"#
                .into(),
        });
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let receipt = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert!(
            receipt.result_json.contains("stored"),
            "{}",
            receipt.result_json
        );
        assert!(payment.calls.is_empty(), "{:?}", payment.calls);
        assert!(!repository.calls.contains(&"increment".to_string()));
    }

    #[test]
    fn ambiguous_portal_failure_reuses_provider_key_under_a_new_command_key() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            portal_url: Some("https://billing.stripe.com/p/session/test_1".into()),
            portal_failures: 1,
            ..FakePayment::default()
        };
        let error = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "STRIPE_PAYMENT_PORT_UNAVAILABLE");
        assert!(!repository.calls.contains(&"increment".to_string()));
        let retry = PaymentCommand::Portal(Portal {
            key: CommandKey::new("billing:pay:0002").unwrap(),
            expected_version: 2,
            reason: "Open the billing portal".into(),
        });
        let receipt = execute(
            &owner(),
            &retry,
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(
            receipt.result_json,
            r#"{"ok":true,"url":"https://billing.stripe.com/p/session/test_1"}"#
        );
        assert_eq!(payment.calls.len(), 2, "{:?}", payment.calls);
        assert_eq!(payment.calls[0], payment.calls[1]);
    }

    #[test]
    fn ambiguous_auto_failure_reuses_card_key_under_a_new_command_key() {
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            card: Some(card_candidate()),
            ..FakePayment::default()
        };
        let first = PaymentCommand::PaymentMode(PaymentMode {
            key: key(),
            expected_version: 2,
            reason: "Switch to automatic payment".into(),
            payment_mode: Some("auto".into()),
            consent: Some(true),
        });
        execute(
            &owner(),
            &first,
            &mut repo(),
            &mut customer,
            &mut payment,
        )
        .unwrap();
        let retry = PaymentCommand::PaymentMode(PaymentMode {
            key: CommandKey::new("billing:pay:0002").unwrap(),
            expected_version: 2,
            reason: "Switch to automatic payment".into(),
            payment_mode: Some("auto".into()),
            consent: Some(true),
        });
        execute(
            &owner(),
            &retry,
            &mut repo(),
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(
            payment.calls,
            [
                "first-card:cus_123".to_string(),
                format!("set-default:cus_123:pm_123:erpx-billing-card-{HASH}"),
                "first-card:cus_123".to_string(),
                format!("set-default:cus_123:pm_123:erpx-billing-card-{HASH}"),
            ]
        );
    }

    #[test]
    fn ambiguous_manual_failure_reuses_stop_keys_under_a_new_command_key() {
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let manual_repo = || {
            let mut repository = repo();
            repository.open_invoices = vec![
                OpenInvoiceSnapshot {
                    id: "inv_1".into(),
                    stripe_id: "in_1".into(),
                },
                OpenInvoiceSnapshot {
                    id: "inv_2".into(),
                    stripe_id: "in_2".into(),
                },
            ];
            repository
        };
        let first = PaymentCommand::PaymentMode(PaymentMode {
            key: key(),
            expected_version: 2,
            reason: "Switch to manual payment".into(),
            payment_mode: Some("manual".into()),
            consent: None,
        });
        execute(
            &owner(),
            &first,
            &mut manual_repo(),
            &mut customer,
            &mut payment,
        )
        .unwrap();
        let retry = PaymentCommand::PaymentMode(PaymentMode {
            key: CommandKey::new("billing:pay:0002").unwrap(),
            expected_version: 2,
            reason: "Switch to manual payment".into(),
            payment_mode: Some("manual".into()),
            consent: None,
        });
        execute(
            &owner(),
            &retry,
            &mut manual_repo(),
            &mut customer,
            &mut payment,
        )
        .unwrap();
        assert_eq!(
            payment.calls,
            [
                format!("pause:in_1:erpx-stop-auto-{HASH}-inv_1"),
                format!("pause:in_2:erpx-stop-auto-{HASH}-inv_2"),
                format!("pause:in_1:erpx-stop-auto-{HASH}-inv_1"),
                format!("pause:in_2:erpx-stop-auto-{HASH}-inv_2"),
            ]
        );
    }

    #[test]
    fn key_conflict_and_version_conflict_are_exact() {
        let mut repository = repo();
        repository.preset_receipt = Some(ReceiptSnapshot {
            digest: "b".repeat(64),
            result_json: r#"{"ok":true}"#.into(),
        });
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let error = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "KEY_CONFLICT");
        assert!(payment.calls.is_empty(), "{:?}", payment.calls);

        let mut repository = repo();
        repository.account.as_mut().unwrap().version = 9;
        let error = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "VERSION_CONFLICT");
        assert!(payment.calls.is_empty(), "{:?}", payment.calls);
    }

    #[test]
    fn untrusted_portal_link_host_is_rejected() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment {
            portal_url: Some("https://evil.example.test/x".into()),
            ..FakePayment::default()
        };
        let error = execute(
            &owner(),
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "INVALID_STRIPE_URL");
        assert!(!repository.calls.contains(&"increment".to_string()));
    }

    #[test]
    fn actor_gate_rejects_auditor_and_wrong_holding_before_any_work() {
        let mut repository = repo();
        let mut customer = FakeCustomer::default();
        let mut payment = FakePayment::default();
        let auditor = BillingActor {
            role: "platform_auditor".into(),
            ..platform_admin()
        };
        let error = execute(
            &auditor,
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "FORBIDDEN");

        let wrong = BillingActor {
            holding_id: Some(HoldingId::new("h002").unwrap()),
            ..owner()
        };
        let error = execute(
            &wrong,
            &portal_command(),
            &mut repository,
            &mut customer,
            &mut payment,
        )
        .unwrap_err();
        assert_eq!(error.code, "FORBIDDEN");
        assert!(repository.calls.is_empty(), "{:?}", repository.calls);
        assert!(payment.calls.is_empty(), "{:?}", payment.calls);
    }

    #[test]
    fn default_ports_fail_closed() {
        let mut repository = repo();
        let mut customer = UnavailableStripeCustomer;
        let mut payment = UnavailableStripePayment;
        let error = block_on(execute_payment_command(
            PaymentFacts {
                actor: &owner(),
                target: &holding(),
                command: &portal_command(),
                return_url: RETURN_URL,
                now: now(),
            },
            &mut repository,
            &mut customer,
            &mut payment,
        ))
        .unwrap_err();
        assert_eq!(error.code, "STRIPE_PAYMENT_PORT_UNAVAILABLE");

        repository.account.as_mut().unwrap().customer_id = None;
        let mut payment = FakePayment {
            portal_url: Some("https://billing.stripe.com/p/x".into()),
            ..FakePayment::default()
        };
        let error = block_on(execute_payment_command(
            PaymentFacts {
                actor: &owner(),
                target: &holding(),
                command: &portal_command(),
                return_url: RETURN_URL,
                now: now(),
            },
            &mut repository,
            &mut customer,
            &mut payment,
        ))
        .unwrap_err();
        assert_eq!(error.code, "STRIPE_CUSTOMER_PORT_UNAVAILABLE");
    }
}
