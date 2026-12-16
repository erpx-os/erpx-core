//! PostgreSQL adapter for native `portal` / `setup` /
//! `resolve-legacy` / `payment-mode`.
//!
//! The shared steps (digest, locks, receipt, account ensure/CAS, the
//! advance loop, customer retention, version bump, audit, receipt)
//! delegate to [`PgBillingEnrollCommand`] so their SQL has one owner.
//! The payment-mode writes mirror the owner-write kinds
//! (`retain_consented_card`, `billing_rd_automatic_open_invoices`,
//! `queue_manual_invoice`, `withdraw_consent`, `set_payment_mode`) in
//! `billing_owner_write.rs`. The caller owns the serializable Control
//! transaction; no commit happens here and no Stripe call is made
//! here (the mint and payment operations are composition ports).
use crate::adapters::enroll_postgres::PgBillingEnrollCommand;
use crate::application::BillingFuture;
use crate::application::approve_target::{NewPeriod, ScheduledChange, StripeCustomerPort};
use crate::application::cost::{AuditEntry, ReceiptSnapshot};
use crate::application::enroll::{BillingEnrollRepository, EnrollAccountSnapshot};
use crate::application::payment_command::{
    BillingPaymentCommandRepository, OpenInvoiceSnapshot, PaymentFacts, StripePaymentPort,
    UnavailableStripePayment,
};
use crate::domain::approve_target::{AdvanceEnrollment, AdvancePlan};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("BILLING_COMMAND_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("BILLING_COMMAND_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub struct PgBillingPaymentCommand<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgBillingPaymentCommand<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    fn enroll(&mut self) -> PgBillingEnrollCommand<'_> {
        PgBillingEnrollCommand::new(&mut *self.connection)
    }
}

impl BillingEnrollRepository for PgBillingPaymentCommand<'_> {
    type Error = Error;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move { self.enroll().digest(value).await })
    }
    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move { self.enroll().lock_holding(holding).await })
    }
    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move { self.enroll().lock_command(key).await })
    }
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move { self.enroll().receipt(key).await })
    }
    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().holding_exists(holding).await })
    }
    fn ensure_account<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move { self.enroll().ensure_account(holding, now).await })
    }
    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<EnrollAccountSnapshot>, Self::Error> {
        Box::pin(async move { self.enroll().account_for_update(holding).await })
    }
    fn active_enrollment_for_advance<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<AdvanceEnrollment>, Self::Error> {
        Box::pin(async move { self.enroll().active_enrollment_for_advance(holding).await })
    }
    fn latest_enrollment_period_end<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            self.enroll()
                .latest_enrollment_period_end(enrollment_id)
                .await
        })
    }
    fn record_scheduled_change<'a>(
        &'a mut self,
        change: ScheduledChange<'a>,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().record_scheduled_change(change).await })
    }
    fn end_enrollment<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().end_enrollment(enrollment_id).await })
    }
    fn activate_pending_plan<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        plan_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.enroll()
                .activate_pending_plan(enrollment_id, plan_id)
                .await
        })
    }
    fn effective_plan<'a>(
        &'a mut self,
        plan_id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<AdvancePlan>, Self::Error> {
        Box::pin(async move { self.enroll().effective_plan(plan_id, month).await })
    }
    fn create_billing_period<'a>(
        &'a mut self,
        period: NewPeriod<'a>,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().create_billing_period(period).await })
    }
    fn close_elapsed_periods<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().close_elapsed_periods(holding, now).await })
    }
    fn active_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move { self.enroll().active_enrollment(holding).await })
    }
    fn retain_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        customer_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().retain_customer(holding, customer_id).await })
    }
    fn enroll<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        plan_id: &'a str,
        started_at: i64,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().enroll(id, holding, plan_id, started_at).await })
    }
    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            self.enroll()
                .increment_account_version(holding, expected_version)
                .await
        })
    }
    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.enroll().insert_audit(entry, now).await })
    }
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.enroll()
                .insert_receipt(key, digest, result_json, now)
                .await
        })
    }
    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move { self.enroll().serialized_receipt(key).await })
    }
}

impl BillingPaymentCommandRepository for PgBillingPaymentCommand<'_> {
    fn retain_consented_card<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        card_json: &'a str,
        now: TimestampMillis,
        actor_user_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_accounts SET card_json=$2,consent_at=$3,consent_actor=$4 \
                 WHERE holding_id=$1",
            )
            .bind(holding.as_str())
            .bind(card_json)
            .bind(now.get())
            .bind(actor_user_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn automatic_open_invoices<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Vec<OpenInvoiceSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let rows = sqlx::query(
                "SELECT id,stripe_id FROM billing_invoices \
                 WHERE holding_id=$1 AND status='open' AND payment_mode='auto'",
            )
            .bind(holding.as_str())
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok::<_, Error>(OpenInvoiceSnapshot {
                        id: row.try_get("id")?,
                        stripe_id: row.try_get("stripe_id")?,
                    })
                })
                .collect()
        })
    }

    fn queue_manual_invoice<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        invoice_id: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_jobs(id,holding_id,invoice_id,kind,next_at,created_at) \
                 VALUES($1,$2,$3,'manual',$4,$4) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(invoice_id)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn withdraw_consent<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_accounts SET consent_at=NULL,consent_actor=NULL \
                 WHERE holding_id=$1",
            )
            .bind(holding.as_str())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn set_payment_mode<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        mode: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed =
                sqlx::query("UPDATE billing_accounts SET payment_mode=$2 WHERE holding_id=$1")
                    .bind(holding.as_str())
                    .bind(mode)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
            Ok(changed == 1)
        })
    }
}

/// Payment command on the caller's serializable Control transaction
/// with both fail-closed Stripe ports: any command needing a mint or
/// a payment operation is rejected, never faked. Composition that can
/// call Stripe must call [`execute_payment_command_with_stripe_ports`]
/// with its real ports.
pub async fn execute_payment_command(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::payment_command::PaymentCommand,
    return_url: &str,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, Error> {
    let mut customer_port = crate::application::approve_target::UnavailableStripeCustomer;
    let mut payment_port = UnavailableStripePayment;
    crate::application::payment_command::execute_payment_command(
        PaymentFacts {
            actor,
            target,
            command,
            return_url,
            now,
        },
        &mut PgBillingPaymentCommand::new(connection),
        &mut customer_port,
        &mut payment_port,
    )
    .await
}

/// Payment command with composition-provided Stripe ports. Port
/// errors are carried through the transaction error type.
pub async fn execute_payment_command_with_stripe_ports<C, P>(
    connection: &mut PgConnection,
    facts: PaymentFacts<'_>,
    customer_port: &mut C,
    payment_port: &mut P,
) -> Result<crate::domain::command::CommandReceipt, Error>
where
    C: StripeCustomerPort<Error = BusinessError>,
    P: StripePaymentPort<Error = BusinessError>,
{
    crate::application::payment_command::execute_payment_command(
        facts,
        &mut PgBillingPaymentCommand::new(connection),
        customer_port,
        payment_port,
    )
    .await
}
