//! PostgreSQL adapter for the native `enroll` command.
//!
//! SQL mirrors the owner-write kinds (`ensure_account`,
//! `billing_rd_locked_account`, `billing_rd_active_enrollment_lock`,
//! `enroll`, `retain_customer`, `billing_rd_active_enrollment`) in
//! `billing_owner_write.rs` and the Pg approve-target adapter in
//! `target.rs`. The caller owns the serializable Control transaction; no
//! commit happens here and no Stripe call is made here (the customer mint
//! and legacy subscription history are composition ports).
use crate::application::BillingFuture;
use crate::application::approve_target::{NewPeriod, ScheduledChange, StripeCustomerPort};
use crate::application::cost::{AuditEntry, ReceiptSnapshot};
use crate::application::enroll::{
    BillingEnrollRepository, EnrollAccountSnapshot, StripeLegacySubscriptionsPort,
    UnavailableStripeLegacySubscriptions,
};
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

fn source_invalid() -> BusinessError {
    crate::domain::target::source_invalid()
}

pub struct PgBillingEnrollCommand<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgBillingEnrollCommand<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl BillingEnrollRepository for PgBillingEnrollCommand<'_> {
    type Error = Error;

    fn digest<'a>(&'a mut self, value: &'a str) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing:{}", holding.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }

    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)",
            )
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn ensure_account<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(
                "INSERT INTO billing_accounts(holding_id,customer_id,created_at) \
                 SELECT $1,(SELECT customer_id FROM beta_billing WHERE holding_id=$1),$2 \
                 ON CONFLICT DO NOTHING",
            )
            .bind(holding.as_str())
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<EnrollAccountSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT version,customer_id FROM billing_accounts \
                 WHERE holding_id=$1 FOR UPDATE",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(EnrollAccountSnapshot {
                    version: i64::from(row.try_get::<i32, _>("version")?),
                    customer_id: row.try_get("customer_id")?,
                })
            })
            .transpose()
        })
    }

    fn active_enrollment_for_advance<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<crate::domain::approve_target::AdvanceEnrollment>, Self::Error>
    {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT id,plan_id,started_at,pending_plan,pending_end,effective_at \
                 FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL \
                 FOR UPDATE",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(crate::domain::approve_target::AdvanceEnrollment {
                    id: row.try_get("id")?,
                    plan_id: row.try_get("plan_id")?,
                    started_at: row.try_get("started_at")?,
                    pending_plan: row.try_get("pending_plan")?,
                    pending_end: row.try_get("pending_end")?,
                    effective_at: row.try_get("effective_at")?,
                })
            })
            .transpose()
        })
    }

    fn latest_enrollment_period_end<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query_scalar(
                "SELECT end_at FROM billing_periods WHERE enrollment_id=$1 \
                 ORDER BY month DESC LIMIT 1",
            )
            .bind(enrollment_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }

    fn record_scheduled_change<'a>(
        &'a mut self,
        change: ScheduledChange<'a>,
    ) -> BillingFuture<'a, bool, Self::Error> {
        let ScheduledChange {
            id,
            holding,
            actor,
            kind,
            reason,
            details_json,
            now,
        } = change;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(actor)
            .bind(kind)
            .bind(reason)
            .bind(details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn end_enrollment<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_enrollments SET ended_at=effective_at,pending_end=FALSE,effective_at=NULL WHERE id=$1",
            )
            .bind(enrollment_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn activate_pending_plan<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        plan_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_enrollments SET plan_id=$2,pending_plan=NULL,effective_at=NULL WHERE id=$1",
            )
            .bind(enrollment_id)
            .bind(plan_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn effective_plan<'a>(
        &'a mut self,
        plan_id: &'a str,
        month: &'a str,
    ) -> BillingFuture<'a, Option<crate::domain::approve_target::AdvancePlan>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT id,revision,support_satang FROM billing_plans \
                 WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1",
            )
            .bind(plan_id)
            .bind(month)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(crate::domain::approve_target::AdvancePlan {
                    id: row.try_get("id")?,
                    revision: i64::from(row.try_get::<i32, _>("revision")?),
                    support_satang: row.try_get("support_satang")?,
                })
            })
            .transpose()
        })
    }

    fn create_billing_period<'a>(
        &'a mut self,
        period: NewPeriod<'a>,
    ) -> BillingFuture<'a, bool, Self::Error> {
        let NewPeriod {
            id,
            holding,
            enrollment_id,
            month,
            start,
            end,
            plan_id,
            plan_revision,
            support_satang,
        } = period;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_periods(id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(enrollment_id)
            .bind(month)
            .bind(start)
            .bind(end)
            .bind(plan_id)
            .bind(i32::try_from(plan_revision).map_err(|_| source_invalid())?)
            .bind(support_satang)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn close_elapsed_periods<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_periods SET closed_at=$2 WHERE holding_id=$1 AND end_at<=$2 AND closed_at IS NULL",
            )
            .bind(holding.as_str())
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed >= 1)
        })
    }

    fn active_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query_scalar(
                "SELECT id FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }

    fn retain_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        customer_id: &'a str,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed =
                sqlx::query("UPDATE billing_accounts SET customer_id=$2 WHERE holding_id=$1")
                    .bind(holding.as_str())
                    .bind(customer_id)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
            Ok(changed == 1)
        })
    }

    fn enroll<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        plan_id: &'a str,
        started_at: i64,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES($1,$2,$3,$4)",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(plan_id)
            .bind(started_at)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "UPDATE billing_accounts SET version=version+1 \
                 WHERE holding_id=$1 AND version=$2 RETURNING version",
            )
            .bind(holding.as_str())
            .bind(expected_version)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.map(|row| i64::from(row.get::<i32, _>("version"))))
        })
    }

    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(format!("billing-audit-{}", entry.key))
            .bind(entry.target.as_str())
            .bind(entry.actor.user_id.as_str())
            .bind(entry.action)
            .bind(entry.reason)
            .bind(entry.details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_receipts(id,digest,result_json,created_at) \
                 VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(digest)
            .bind(result_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> BillingFuture<'a, Option<ReceiptSnapshot>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, Error>(ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }
}

/// Enroll on the caller's serializable Control transaction with both
/// fail-closed Stripe ports: an enrollment for an account without a
/// customer, or any enrollment at all without a subscriptions port, is
/// rejected, never minted or faked. Composition that can call Stripe
/// must call [`execute_enroll_with_stripe_ports`] with its real ports.
pub async fn execute_enroll(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::enroll::Enroll,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, Error> {
    let mut customer_port = crate::application::approve_target::UnavailableStripeCustomer;
    let mut subscriptions_port = UnavailableStripeLegacySubscriptions;
    crate::application::enroll::execute_enroll(
        actor,
        target,
        command,
        &mut PgBillingEnrollCommand::new(connection),
        &mut customer_port,
        &mut subscriptions_port,
        now,
    )
    .await
}

/// Enroll with composition-provided Stripe ports. Port errors are carried
/// through the transaction error type.
pub async fn execute_enroll_with_stripe_ports<C, S>(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::enroll::Enroll,
    customer_port: &mut C,
    subscriptions_port: &mut S,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, Error>
where
    C: StripeCustomerPort<Error = BusinessError>,
    S: StripeLegacySubscriptionsPort<Error = BusinessError>,
{
    crate::application::enroll::execute_enroll(
        actor,
        target,
        command,
        &mut PgBillingEnrollCommand::new(connection),
        customer_port,
        subscriptions_port,
        now,
    )
    .await
}
