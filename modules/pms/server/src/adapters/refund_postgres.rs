//! PostgreSQL adapter for the native PMS booking-refund slice.
//!
//! Only PMS-owned rows are read or written: `pms_booking_payments`,
//! `pms_booking_refund_requests`, `pms_booking_allocations`, `pms_booking_*`
//! attempts and `pms_records`/`pms_properties`. The caller owns the
//! transaction; this adapter never commits, retries, calls a provider or mints
//! authority.
use crate::application::refund::{PmsRefundProperty, PmsRefundRepository};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::refund::{
    MAX_REFUND_ROWS, PmsRefundFinanceRow, PmsRefundPayment, PmsRefundPrior, PmsRefundRequest,
    PmsRefundSource, record_invalid_for_adapter, unavailable,
};
use crate::domain::room_board::{PmsRecord, record_not_found};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

fn payment_row(row: &PgRow) -> Result<PmsRefundPayment, Error> {
    Ok(PmsRefundPayment {
        id: row.try_get("id")?,
        property_id: row.try_get("property_id")?,
        reservation_id: row.try_get("reservation_id")?,
        company_id: row.try_get("company_id")?,
        holding_slug: row.try_get("holding_slug")?,
        account_id: row.try_get("account_id")?,
        livemode: row.try_get("livemode")?,
        amount_minor: row.try_get("amount_minor")?,
        currency: row.try_get("currency")?,
        status: row.try_get("status")?,
        checkout_id: row.try_get("checkout_id")?,
        checkout_url: row.try_get("checkout_url")?,
        expires_at: row.try_get("expires_at")?,
        refund_state: row.try_get("refund_state")?,
        clearing_account: row.try_get::<Option<String>, _>("clearing_account")?,
        methods_json: row.try_get("methods_json")?,
        created_at: row.try_get("created_at")?,
        provider_succeeded_at: row.try_get("provider_succeeded_at")?,
    })
}

fn request_row(row: &PgRow) -> Result<PmsRefundRequest, Error> {
    Ok(PmsRefundRequest {
        id: row.try_get("id")?,
        payment_id: row.try_get("payment_id")?,
        amount_minor: row.try_get("amount_minor")?,
        allocations_json: row.try_get("allocations_json")?,
        reason: row.try_get("reason")?,
        requested_by: row.try_get("requested_by")?,
        approved_by: row.try_get("approved_by")?,
        provider_id: row.try_get("provider_id")?,
        state: row.try_get("state")?,
        // `generation` is INTEGER in Postgres; widen to the domain i64.
        generation: i64::from(row.try_get::<i32, _>("generation")?),
        legacy_review: row.try_get("legacy_review").unwrap_or(false),
    })
}

fn record_row(row: &PgRow) -> Result<PmsRecord, Error> {
    let raw: String = row.try_get("data_json")?;
    let data: Value = serde_json::from_str(&raw).map_err(|_| Error::from(record_invalid()))?;
    Ok(PmsRecord {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        version: row.try_get("version")?,
        updated_at: row.try_get("updated_at")?,
        data,
    })
}

fn record_json(record: &PmsRecord) -> Result<String, Error> {
    serde_json::to_string(&record.data).map_err(|_| Error::from(record_invalid()))
}

fn record_invalid() -> BusinessError {
    record_invalid_for_adapter()
}

/// PMS-owned refund repository bound to one caller-owned connection.
pub struct PgPmsRefundRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPmsRefundRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl PmsRefundRepository for PgPmsRefundRepository<'_> {
    type Error = Error;

    fn payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT * FROM pms_booking_payments WHERE id=$1 AND property_id=$2 FOR UPDATE",
            )
            .bind(payment_id)
            .bind(property_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(payment_row).transpose()
        })
    }

    fn payment_by_id<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query("SELECT * FROM pms_booking_payments WHERE id=$1")
                .bind(payment_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref().map(payment_row).transpose()
        })
    }

    fn request<'a>(
        &'a mut self,
        request_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundRequest>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query("SELECT * FROM pms_booking_refund_requests WHERE id=$1")
                .bind(request_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref().map(request_row).transpose()
        })
    }

    fn locked_request<'a>(
        &'a mut self,
        request_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundRequest>, Self::Error> {
        Box::pin(async move {
            let row =
                sqlx::query("SELECT * FROM pms_booking_refund_requests WHERE id=$1 FOR UPDATE")
                    .bind(request_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
            row.as_ref().map(request_row).transpose()
        })
    }

    fn payment_status_for_update<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query("SELECT status FROM pms_booking_payments WHERE id=$1 FOR UPDATE")
                .bind(payment_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| row.try_get("status").map_err(Error::from))
                .transpose()
        })
    }

    fn request_with_payment_context<'a>(
        &'a mut self,
        request_id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<crate::domain::refund::PmsRefundRequestContext>, Self::Error>
    {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT r.*,p.property_id,p.account_id,p.livemode \
                 FROM pms_booking_refund_requests r \
                 JOIN pms_booking_payments p ON p.id=r.payment_id \
                 WHERE r.id=$1 AND p.company_id=$2",
            )
            .bind(request_id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(crate::domain::refund::PmsRefundRequestContext {
                    request: request_row(&row)?,
                    property_id: row.try_get("property_id")?,
                    account_id: row.try_get("account_id")?,
                    livemode: row.try_get("livemode")?,
                })
            })
            .transpose()
        })
    }

    fn sources<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRefundSource>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT stay_id,guest_account_id,entry_id,amount_minor \
                 FROM pms_booking_allocations WHERE payment_id=$1 ORDER BY stay_id",
            )
            .bind(payment_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok(PmsRefundSource {
                        stay_id: row.try_get("stay_id")?,
                        guest_account_id: row.try_get("guest_account_id")?,
                        entry_id: row.try_get("entry_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                    })
                })
                .collect()
        })
    }

    fn previous<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRefundPrior>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT amount_minor,allocations_json FROM pms_booking_refund_requests \
                 WHERE payment_id=$1 ORDER BY created_at LIMIT 101",
            )
            .bind(payment_id)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > 100 {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "There are more refunds than this view can read.",
                )));
            }
            rows.iter()
                .map(|row| {
                    Ok(PmsRefundPrior {
                        amount_minor: row.try_get("amount_minor")?,
                        allocations_json: row.try_get("allocations_json")?,
                    })
                })
                .collect()
        })
    }

    fn account<'a>(
        &'a mut self,
        property_id: &'a str,
        account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND id=$2 AND kind='guest_account' FOR UPDATE",
            )
            .bind(property_id)
            .bind(account_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(record_row).transpose()
        })
    }

    fn property<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundProperty>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,business_date,config_json FROM pms_properties WHERE id=$1",
            )
            .bind(property_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref()
                .map(|row| {
                    Ok(PmsRefundProperty {
                        id: row.try_get("id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        business_date: row.try_get("business_date")?,
                        config_json: row.try_get("config_json")?,
                    })
                })
                .transpose()
        })
    }

    fn save_account<'a>(
        &'a mut self,
        account: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if account.version < 2 {
                return Err(Error::from(record_invalid()));
            }
            let data = record_json(account)?;
            let changed = sqlx::query(
                "UPDATE pms_records SET data_json=$1::jsonb,version=$2,updated_at=$3 \
                 WHERE id=$4 AND kind='guest_account' AND version=$5",
            )
            .bind(data)
            .bind(account.version)
            .bind(account.updated_at)
            .bind(&account.id)
            .bind(account.version - 1)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if changed != 1 {
                return Err(Error::from(crate::domain::refund::conflict(
                    "PMS_REFUND_STATE",
                    "Refund state changed",
                )));
            }
            Ok(())
        })
    }

    fn insert_entry<'a>(
        &'a mut self,
        property_id: &'a str,
        entry: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if entry.kind != "entry" || entry.version != 1 {
                return Err(Error::from(record_invalid()));
            }
            let data = record_json(entry)?;
            let changed = sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
                 VALUES($1,$2,'entry',$3::jsonb,$4,$5) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&entry.id)
            .bind(property_id)
            .bind(data)
            .bind(entry.version)
            .bind(entry.updated_at)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if changed == 0 {
                // A replayed settle attempt keeps the first retained entry.
                return Ok(());
            }
            Ok(())
        })
    }

    fn insert_request<'a>(
        &'a mut self,
        request: &'a PmsRefundRequest,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_refund_requests(\
                   id,payment_id,amount_minor,allocations_json,reason,requested_by,state,\
                   created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,'requested',$7,$7) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&request.id)
            .bind(&request.payment_id)
            .bind(request.amount_minor)
            .bind(&request.allocations_json)
            .bind(&request.reason)
            .bind(&request.requested_by)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_refund<'a>(
        &'a mut self,
        payment_id: &'a str,
        state: &'a str,
        requested_at: Option<i64>,
        approved_by: Option<&'a str>,
        refund_id: Option<&'a str>,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_payments SET \
                   refund_state=COALESCE($2,refund_state),\
                   refund_requested_at=COALESCE($3,refund_requested_at),\
                   refund_approved_by=COALESCE($4,refund_approved_by),\
                   refund_id=COALESCE($5,refund_id),updated_at=$6 \
                 WHERE id=$1",
            )
            .bind(payment_id)
            .bind(state)
            .bind(requested_at)
            .bind(approved_by)
            .bind(refund_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn update_request<'a>(
        &'a mut self,
        request_id: &'a str,
        state: &'a str,
        approved_by: Option<&'a str>,
        provider_id: Option<&'a str>,
        last_error: Option<&'a str>,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let retrying = state == "approved" && last_error.is_some();
            sqlx::query(
                "UPDATE pms_booking_refund_requests SET \
                   state=$2,\
                   approved_by=COALESCE($3,approved_by),\
                   provider_id=CASE WHEN $7 THEN NULL ELSE COALESCE($4,provider_id) END,\
                   generation=CASE WHEN $7 THEN generation+1 ELSE generation END,\
                   last_error=CASE WHEN $2='succeeded' THEN NULL ELSE COALESCE($5,last_error) END,\
                   legacy_review=CASE WHEN $2='approved' THEN false ELSE legacy_review END,\
                   updated_at=$6 \
                 WHERE id=$1",
            )
            .bind(request_id)
            .bind(state)
            .bind(approved_by)
            .bind(provider_id)
            .bind(last_error)
            .bind(now)
            .bind(retrying)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_attempt<'a>(
        &'a mut self,
        request_id: &'a str,
        generation: i64,
        provider_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_refund_attempts(request_id,generation,provider_id,created_at) \
                 VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
            )
            .bind(request_id)
            .bind(generation)
            .bind(provider_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn bind_provider_refund<'a>(
        &'a mut self,
        request_id: &'a str,
        payment_id: &'a str,
        provider_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_refund_requests SET provider_id=$2,state='processing',updated_at=$3 \
                 WHERE id=$1 AND provider_id IS NULL",
            )
            .bind(request_id)
            .bind(provider_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            sqlx::query(
                "UPDATE pms_booking_payments SET refund_id=$2,refund_state='processing',updated_at=$3 \
                 WHERE id=$1",
            )
            .bind(payment_id)
            .bind(provider_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn finance_rows<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRefundFinanceRow>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT r.id,p.id payment_id,p.property_id,r.amount_minor,p.status,\
                        r.state refund_state,r.last_error,r.reason,r.created_at,\
                        (p.status='refund_review' AND r.state='requested' \
                         AND r.allocations_json::jsonb='[]'::jsonb \
                         AND NOT EXISTS(SELECT 1 FROM pms_records e WHERE e.property_id=p.property_id \
                           AND e.kind='entry' \
                           AND e.data_json::jsonb->>'sourceKey'='online-payment:'||p.id)) needs_receipt_recovery \
                 FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id \
                 WHERE p.company_id=$1 ORDER BY r.created_at DESC LIMIT $2",
            )
            .bind(company_id)
            .bind(MAX_REFUND_ROWS as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > MAX_REFUND_ROWS {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "There are more refunds than this view can read.",
                )));
            }
            rows.iter()
                .map(|row| {
                    Ok(PmsRefundFinanceRow {
                        id: row.try_get("id")?,
                        payment_id: row.try_get("payment_id")?,
                        property_id: row.try_get("property_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                        status: row.try_get("status")?,
                        refund_state: row.try_get("refund_state")?,
                        last_error: row.try_get("last_error")?,
                        reason: row.try_get("reason")?,
                        created_at: row.try_get("created_at")?,
                        needs_receipt_recovery: row.try_get("needs_receipt_recovery")?,
                    })
                })
                .collect()
        })
    }

    fn refundable_requests<'a>(
        &'a mut self,
        request_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRefundRequest>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT * FROM pms_booking_refund_requests \
                 WHERE (id=$1 OR payment_id=$1) \
                   AND state IN ('approved','processing','requires_action') \
                 ORDER BY created_at LIMIT 21",
            )
            .bind(request_id)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > 20 {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "There are more refunds than this view can read.",
                )));
            }
            rows.iter().map(request_row).collect()
        })
    }

    fn approval_target<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT r.id,p.property_id FROM pms_booking_refund_requests r \
                 JOIN pms_booking_payments p ON p.id=r.payment_id \
                 WHERE (r.id=$1 OR p.id=$1) AND p.company_id=$2 AND r.state='requested' \
                 ORDER BY r.created_at LIMIT 1",
            )
            .bind(id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref()
                .map(|row| Ok((row.try_get("id")?, row.try_get("property_id")?)))
                .transpose()
        })
    }

    fn recovery_payment<'a>(
        &'a mut self,
        request_id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRefundPayment>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT p.* FROM pms_booking_payments p \
                 JOIN pms_booking_refund_requests r ON r.payment_id=p.id \
                 WHERE r.id=$1 AND p.company_id=$2 AND p.status='refund_review' \
                   AND r.state='requested'",
            )
            .bind(request_id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(payment_row).transpose()
        })
    }

    fn stay_account<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT data_json::jsonb->>'guestAccountId' account_id FROM pms_records \
                 WHERE property_id=$1 AND kind='stay' \
                   AND data_json::jsonb->>'reservationId'=$2 \
                 ORDER BY id LIMIT 1",
            )
            .bind(property_id)
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.and_then(|row| {
                row.try_get::<Option<String>, _>("account_id")
                    .ok()
                    .flatten()
            }))
        })
    }

    fn receipt_entry<'a>(
        &'a mut self,
        property_id: &'a str,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND kind='entry' \
                   AND data_json::jsonb->>'sourceKey'='online-payment:'||$2 \
                 ORDER BY id LIMIT 1",
            )
            .bind(property_id)
            .bind(payment_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(record_row).transpose()
        })
    }

    fn unallocated_receipt_entry<'a>(
        &'a mut self,
        property_id: &'a str,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND kind='entry' \
                   AND data_json::jsonb->>'sourceKey'='online-payment:'||$2 \
                   AND data_json::jsonb->>'description'='payment.unallocated' \
                 ORDER BY id LIMIT 1",
            )
            .bind(property_id)
            .bind(payment_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(record_row).transpose()
        })
    }

    fn mark_receipt_recovered<'a>(
        &'a mut self,
        payment_id: &'a str,
        provider_intent_id: &'a str,
        succeeded_at: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_payments SET paid_at=$2,provider_succeeded_at=$2,\
                   payment_intent_id=$3,last_error=NULL,updated_at=$4 WHERE id=$1",
            )
            .bind(payment_id)
            .bind(succeeded_at)
            .bind(provider_intent_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn append_reservation_history<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
        actor_id: &'a str,
        action: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT data_json FROM pms_records \
                 WHERE property_id=$1 AND id=$2 AND kind='reservation' FOR UPDATE",
            )
            .bind(property_id)
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            // Retained TS `record(s, 'reservation', id)` throws when the
            // reservation is absent, rolling the recovery back; never skip
            // the history write silently.
            let Some(row) = row else {
                return Err(Error::from(record_not_found()));
            };
            let raw: String = row.try_get("data_json")?;
            let mut data: Value =
                serde_json::from_str(&raw).map_err(|_| Error::from(record_invalid()))?;
            let Some(object) = data.as_object_mut() else {
                return Err(Error::from(record_invalid()));
            };
            let mut history = object
                .get("history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            history.push(serde_json::json!({"at": now, "actor": actor_id, "action": action}));
            object.insert("history".into(), Value::Array(history));
            sqlx::query(
                "UPDATE pms_records SET data_json=$1::jsonb,version=version+1,updated_at=$2 \
                 WHERE property_id=$3 AND id=$4 AND kind='reservation'",
            )
            .bind(serde_json::to_string(&data).map_err(|_| Error::from(record_invalid()))?)
            .bind(now)
            .bind(property_id)
            .bind(reservation_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("SELECT set_config('erpx.pms_write','on',true)")
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::application::refund::PmsRefundRepository;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    async fn migrate(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
    }

    async fn seed(pool: &DatabasePool) {
        migrate(pool).await;
        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) \
             VALUES('prop-1','co-1','br-1','Riverside','2026-11-04','open','{}',1,'maker',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
             VALUES('res-1','prop-1','reservation','{\"number\":\"BK-1\"}',1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) \
             VALUES('pay-1','prop-1','res-1','co-1','acme','acct-1',false,5000,'THB','cs-1','https://pay.example/cs-1','confirmed',99,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) \
             VALUES('req-1','pay-1',2000,'[]','Guest asked','user-1','requested',0,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        // An approved sibling for the refundable/previous reads, plus a
        // refund_review payment whose requested row awaits receipt
        // recovery (the finance row must flag it for recovery).
        sqlx::query(
            "INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,provider_id,state,generation,created_at,updated_at) \
             VALUES('req-2','pay-1',1000,'[]','Guest asked','user-1','re-9','approved',0,5,5)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) \
             VALUES('pay-2','prop-1','res-1','co-1','acme','acct-1',false,7000,'THB','cs-2','https://pay.example/cs-2','refund_review',99,2,2)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) \
             VALUES('req-3','pay-2',7000,'[]','Guest asked','user-1','requested',0,2,2)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
             VALUES('ga-1','prop-1','guest_account','{\"state\":\"open\",\"due\":0,\"advance\":5000,\"advanceTax\":0,\"deposit\":0,\"refundReserved\":0,\"depositRefundReserved\":0}',1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        // Two stays for one reservation: the LIMIT-1 read must take the
        // snapshot-order first row (`PMS_RD_BOOKING_RECORDS` orders by id,
        // like the retained `records(s,'stay').find(...)`), so updated_at
        // deliberately disagrees with id order here.
        for (id, account, updated_at) in [("stay-b", "ga-b", 3), ("stay-a", "ga-a", 9)] {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
                 VALUES($1,'prop-1','stay',$2::jsonb,1,$3)",
            )
            .bind(id)
            .bind(format!(
                "{{\"reservationId\":\"res-1\",\"guestAccountId\":\"{account}\"}}"
            ))
            .bind(updated_at)
            .execute(pool.raw())
            .await
            .unwrap();
        }
        // `entry-0` shares the receipt tag but is the allocated original and
        // sorts first by id: the sourceKey-only read (recovery) must return
        // it, while the unallocated read must skip past it to `entry-a`.
        for (id, updated_at, description) in [
            ("entry-0", 1, "allocation"),
            ("entry-a", 9, "payment.unallocated"),
            ("entry-receipt", 4, "payment.unallocated"),
        ] {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
                 VALUES($1,'prop-1','entry',$2::jsonb,1,$3)",
            )
            .bind(id)
            .bind(format!(
                "{{\"sourceKey\":\"online-payment:pay-1\",\"description\":\"{description}\"}}"
            ))
            .bind(updated_at)
            .execute(pool.raw())
            .await
            .unwrap();
        }
        // Allocation sources inserted out of stay order (after the stay,
        // guest-account and entry records their FKs reference): the read
        // must still return them ordered by stay_id (retained literal).
        for (id, stay, entry, amount) in [
            ("alloc-b", "stay-b", "entry-receipt", 3000),
            ("alloc-a", "stay-a", "entry-a", 2000),
        ] {
            sqlx::query(
                "INSERT INTO pms_booking_allocations(id,payment_id,stay_id,guest_account_id,entry_id,amount_minor,created_at) \
                 VALUES($1,'pay-1',$2,'ga-1',$3,$4,1)",
            )
            .bind(id)
            .bind(stay)
            .bind(entry)
            .bind(amount)
            .execute(pool.raw())
            .await
            .unwrap();
        }
    }

    #[tokio::test]
    async fn refund_status_and_context_reads() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping refund_status_and_context_reads: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut repository = PgPmsRefundRepository::new(&mut connection);

            assert_eq!(
                repository.payment_status_for_update("pay-1").await.unwrap(),
                Some("confirmed".to_owned())
            );
            assert_eq!(
                repository
                    .payment_status_for_update("missing")
                    .await
                    .unwrap(),
                None
            );

            let payment = repository.payment_by_id("pay-1").await.unwrap().unwrap();
            assert_eq!(payment.currency, "THB");
            assert_eq!(
                payment.checkout_url.as_deref(),
                Some("https://pay.example/cs-1")
            );
            assert_eq!(payment.expires_at, 99);
            assert_eq!(payment.refund_state, None);

            let context = repository
                .request_with_payment_context("req-1", "co-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(context.request.id, "req-1");
            assert_eq!(context.property_id, "prop-1");
            assert_eq!(context.account_id, "acct-1");
            assert!(!context.livemode);
            assert_eq!(
                repository
                    .request_with_payment_context("req-1", "other-co")
                    .await
                    .unwrap(),
                None
            );

            assert_eq!(
                repository.stay_account("prop-1", "res-1").await.unwrap(),
                Some("ga-a".to_owned())
            );
            assert_eq!(
                repository.stay_account("prop-1", "missing").await.unwrap(),
                None
            );
            let receipt = repository
                .receipt_entry("prop-1", "pay-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(receipt.id, "entry-0");
            let unallocated = repository
                .unallocated_receipt_entry("prop-1", "pay-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(unallocated.id, "entry-a");

            // Retained TS `record(...)` throws for a missing reservation, so
            // the history append must fail instead of silently succeeding.
            let missing = repository
                .append_reservation_history(
                    "prop-1",
                    "missing-res",
                    "user-1",
                    "Recovered original unallocated receipt: Recover missing receipt",
                    2,
                )
                .await
                .unwrap_err();
            match missing {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
                }
                PgTransactionError::Persistence(error) => {
                    panic!("expected business error, got persistence error: {error:?}")
                }
            }
            repository
                .append_reservation_history(
                    "prop-1",
                    "res-1",
                    "finance-1",
                    "Recovered original unallocated receipt: Recover missing receipt",
                    2,
                )
                .await
                .unwrap();

            // Remaining SELECT tail parity (retained read literals):
            // sources ordered by stay, previous by created_at, finance
            // rows newest first with the recovery flag, refundable and
            // approval/recovery joins company-scoped.
            let sources = repository.sources("pay-1").await.unwrap();
            assert_eq!(
                sources
                    .iter()
                    .map(|source| source.stay_id.as_str())
                    .collect::<Vec<_>>(),
                ["stay-a", "stay-b"]
            );
            let previous = repository.previous("pay-1").await.unwrap();
            assert_eq!(
                previous
                    .iter()
                    .map(|prior| prior.amount_minor)
                    .collect::<Vec<_>>(),
                [2000, 1000]
            );
            let finance = repository.finance_rows("co-1").await.unwrap();
            assert_eq!(finance.len(), 3);
            assert_eq!(finance[0].id, "req-2");
            let recovery_row = finance.iter().find(|row| row.id == "req-3").unwrap();
            assert!(recovery_row.needs_receipt_recovery);
            assert_eq!(recovery_row.payment_id, "pay-2");
            let refundable = repository.refundable_requests("pay-1").await.unwrap();
            assert_eq!(
                refundable
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                ["req-2"]
            );
            assert_eq!(
                repository.approval_target("req-1", "co-1").await.unwrap(),
                Some(("req-1".to_owned(), "prop-1".to_owned()))
            );
            assert_eq!(
                repository.approval_target("pay-2", "co-1").await.unwrap(),
                Some(("req-3".to_owned(), "prop-1".to_owned()))
            );
            assert_eq!(
                repository
                    .approval_target("req-1", "other-co")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                repository
                    .recovery_payment("req-3", "co-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .id,
                "pay-2"
            );
            assert_eq!(
                repository.recovery_payment("req-1", "co-1").await.unwrap(),
                None
            );
            let property = repository.property("prop-1").await.unwrap().unwrap();
            assert_eq!(property.company_id, "co-1");
            assert_eq!(property.branch_id, "br-1");
            assert!(
                repository
                    .payment("pay-1", "other-prop")
                    .await
                    .unwrap()
                    .is_none()
            );

            // Retained w015/w016: the first provider bind wins on the
            // request (provider_id IS NULL guard); the payment mark is
            // unconditional.
            repository
                .bind_provider_refund("req-1", "pay-1", "re-1", 3)
                .await
                .unwrap();
            repository
                .bind_provider_refund("req-1", "pay-1", "re-2", 4)
                .await
                .unwrap();
            let bound = repository.request("req-1").await.unwrap().unwrap();
            assert_eq!(bound.provider_id.as_deref(), Some("re-1"));
            assert_eq!(bound.state, "processing");

            // Retained w023 retry update: provider cleared, generation
            // bumped, recovery note kept as last_error.
            repository
                .update_request(
                    "req-2",
                    "approved",
                    None,
                    None,
                    Some("Recovery approved by user-2: provider timeout"),
                    9,
                )
                .await
                .unwrap();
            let retried = repository.request("req-2").await.unwrap().unwrap();
            assert_eq!(retried.provider_id, None);
            assert_eq!(retried.generation, 1);
            let note: Option<String> = sqlx::query_scalar(
                "SELECT last_error FROM pms_booking_refund_requests WHERE id='req-2'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                note.as_deref(),
                Some("Recovery approved by user-2: provider timeout")
            );

            // Retained w009 insert is conflict-safe: a replay with a
            // different amount keeps the first row in place.
            let mut replay = repository.request("req-1").await.unwrap().unwrap();
            replay.amount_minor = 9999;
            repository.insert_request(&replay, 9).await.unwrap();
            assert_eq!(
                repository
                    .request("req-1")
                    .await
                    .unwrap()
                    .unwrap()
                    .amount_minor,
                2000
            );

            // Guest-account save is a one-step CAS: the first version-2
            // save lands, a stale replay conflicts instead of overwriting.
            let mut account = repository.account("prop-1", "ga-1").await.unwrap().unwrap();
            account.version = 2;
            account.data["due"] = serde_json::json!(5);
            repository.save_account(&account).await.unwrap();
            let stale = repository.save_account(&account).await.unwrap_err();
            match stale {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "PMS_REFUND_STATE");
                }
                PgTransactionError::Persistence(error) => {
                    panic!("expected business error, got persistence error: {error:?}")
                }
            }

            // Entry inserts are replay-safe (settle entry ids derive from
            // request + source entry, so a retry re-inserts the same id).
            let entry = PmsRecord {
                id: "entry-new".to_owned(),
                kind: "entry".to_owned(),
                version: 1,
                updated_at: 2,
                data: serde_json::json!({"guestAccountId": "ga-1"}),
            };
            repository.insert_entry("prop-1", &entry).await.unwrap();
            repository.insert_entry("prop-1", &entry).await.unwrap();
            drop(repository);
            let raw: String =
                sqlx::query_scalar("SELECT data_json FROM pms_records WHERE id='res-1'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert!(
                raw.contains("Recovered original unallocated receipt: Recover missing receipt")
            );
        })
        .await;
    }
}
