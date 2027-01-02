//! PostgreSQL adapter for the native PMS booking link and private-mail slice.
//!
//! Only PMS-owned rows are read or written: `pms_properties`, `pms_records`,
//! `pms_booking_tokens`, `pms_booking_emails`, `pms_booking_limits`,
//! `pms_booking_receipts`, `pms_booking_payments`, `pms_booking_allocations`,
//! `pms_booking_changes` and `pms_booking_refund_requests`, plus the read-only POS
//! connection/settings rows the retained public-booking flow reads. The
//! caller owns the transaction; this adapter never commits, retries or mints
//! authority. The delivery claim is the retained single-statement
//! `FOR UPDATE SKIP LOCKED` lease.
use crate::application::booking::{
    PmsBookingCatalog, PmsBookingCatalogRow, PmsBookingFailureCode, PmsBookingMailRepository,
    PmsPosConnection, PmsPublicBookingAllocationInsert, PmsPublicBookingChangeInsert,
    PmsPublicBookingChangeLookup, PmsPublicBookingChangePaymentInsert, PmsPublicBookingChangeRow,
    PmsPublicBookingPaymentInsert, PmsPublicBookingPaymentRow, PmsPublicBookingReceipt,
    PmsPublicBookingRefundSourceRow, PmsPublicBookingRepository, PmsPublicBookingSnapshot,
};
use crate::application::room_board::PmsBoardFuture;
use crate::domain::booking::PmsBookingQueuedMail;
use crate::domain::booking::{
    MAX_SUMMARY_ACCOUNTS, MAX_SUMMARY_ENTRIES, MAX_SUMMARY_ROOMS, PmsBookingEmailClaim,
    PmsBookingEmailRow, PmsBookingMailFacts, PmsBookingMailKind, PmsBookingTokenRef,
    PmsBookingTokenRow, read_limit, record_invalid,
};
use crate::domain::money_capture::PmsMoneyQuote;
use crate::domain::refund::{
    PmsRefundPayment, PmsRefundPrior, PmsRefundSelection, PmsRefundSource, conflict, parts_json,
    plan_refund_request, reserve_refund, unavailable,
};
use crate::domain::room_board::{PmsPropertyRow, PmsRecord, not_found};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

/// Drain failure code for composition's pooled drain turn: a business
/// error keeps its code; a persistence failure has none and takes the
/// retained phase fallback (`PMS_PAYMENT_REVIEW` / `PMS_REFUND_REVIEW`).
/// The impl lives here, in the crate that owns the trait, because the
/// runtime crate cannot name it without a dependency cycle.
impl PmsBookingFailureCode for Error {
    fn failure_code(&self, fallback: &str) -> String {
        match self {
            Error::Business(error) => error.code.to_string(),
            Error::Persistence(_) => fallback.to_owned(),
        }
    }
}

const MAX_ROOM_TYPES: usize = 500;

fn property_row(row: &PgRow) -> Result<PmsPropertyRow, Error> {
    Ok(PmsPropertyRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        name: row.try_get("name")?,
        business_date: row.try_get("business_date")?,
        state: row.try_get("state")?,
        config_json: row.try_get("config_json")?,
        version: row.try_get("version")?,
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

fn payment_row(row: &PgRow) -> Result<PmsPublicBookingPaymentRow, Error> {
    Ok(PmsPublicBookingPaymentRow {
        id: row.try_get("id")?,
        property_id: row.try_get("property_id")?,
        reservation_id: row.try_get("reservation_id")?,
        company_id: row.try_get("company_id")?,
        holding_slug: row.try_get("holding_slug")?,
        account_id: row.try_get("account_id")?,
        livemode: row.try_get("livemode")?,
        amount_minor: row.try_get("amount_minor")?,
        checkout_id: row.try_get("checkout_id")?,
        checkout_url: row.try_get("checkout_url")?,
        status: row.try_get("status")?,
        expires_at: row.try_get("expires_at")?,
        refund_state: row.try_get("refund_state")?,
        allocation_json: row.try_get("allocation_json")?,
        methods_json: row.try_get("methods_json")?,
        clearing_account: row.try_get("clearing_account")?,
        created_at: row.try_get("created_at")?,
        payment_intent_id: row.try_get("payment_intent_id")?,
        provider_succeeded_at: row.try_get("provider_succeeded_at")?,
        purpose: row.try_get("purpose")?,
    })
}

const PAYMENT_SELECT: &str = "SELECT id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,checkout_id,checkout_url,status,expires_at,refund_state,allocation_json,methods_json,clearing_account,created_at,payment_intent_id,provider_succeeded_at,COALESCE(purpose,'reservation') AS purpose FROM pms_booking_payments";

/// The `domain::refund` payment facts `plan_refund_request` validates
/// against (the `refund_postgres::payment_row` projection): the retained
/// `requestBookingRefund` window over the same locked payment row.
fn refund_payment_row(row: &PgRow) -> Result<PmsRefundPayment, Error> {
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
        clearing_account: row.try_get("clearing_account")?,
        methods_json: row.try_get("methods_json")?,
        created_at: row.try_get("created_at")?,
        provider_succeeded_at: row.try_get("provider_succeeded_at")?,
    })
}

/// PMS-owned repository bound to one caller-owned connection.
pub struct PgPmsBookingMailRepository<'a> {
    connection: &'a mut PgConnection,
    pos_reads: PmsPosReads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PmsPosReads {
    Split,
    Migration,
}

impl<'a> PgPmsBookingMailRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            pos_reads: PmsPosReads::Split,
        }
    }

    pub fn new_migration(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            pos_reads: PmsPosReads::Migration,
        }
    }

    /// Caller-unit connection for a composition-bound effect port (the
    /// Finance money capture) that must run on this same unit; the
    /// adapter itself still issues no statement through it.
    pub fn connection_mut(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn property(&mut self, property_id: &str) -> Result<PmsPropertyRow, Error> {
        let row = sqlx::query(
            "SELECT id,company_id,branch_id,name,business_date,state,config_json,version \
             FROM pms_properties WHERE id=$1",
        )
        .bind(property_id)
        .fetch_optional(&mut *self.connection)
        .await?
        .ok_or_else(|| Error::from(not_found()))?;
        property_row(&row)
    }

    async fn record(
        &mut self,
        property_id: &str,
        id: &str,
        kind: &str,
    ) -> Result<Option<PmsRecord>, Error> {
        let row = sqlx::query(
            "SELECT id,kind,data_json,version,updated_at FROM pms_records \
             WHERE property_id=$1 AND id=$2 AND kind=$3",
        )
        .bind(property_id)
        .bind(id)
        .bind(kind)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.as_ref().map(record_row).transpose()
    }

    async fn records(
        &mut self,
        sql: &'static str,
        property_id: &str,
        value: &str,
        limit: usize,
        code: &'static str,
    ) -> Result<Vec<PmsRecord>, Error> {
        let rows = sqlx::query(sql)
            .bind(property_id)
            .bind(value)
            .bind(limit as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
        if rows.len() > limit {
            return Err(Error::from(read_limit(code)));
        }
        rows.iter().map(record_row).collect()
    }

    async fn records_bounded(
        &mut self,
        sql: &'static str,
        property_id: &str,
        limit: usize,
        code: &'static str,
    ) -> Result<Vec<PmsRecord>, Error> {
        let rows = sqlx::query(sql)
            .bind(property_id)
            .bind(limit as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
        if rows.len() > limit {
            return Err(Error::from(read_limit(code)));
        }
        rows.iter().map(record_row).collect()
    }
}

impl PmsBookingMailRepository for PgPmsBookingMailRepository<'_> {
    type Error = Error;

    fn load_mail_facts<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBookingMailFacts, Self::Error> {
        Box::pin(async move {
            let property = self.property(property_id).await?;
            let reservation = self
                .record(property_id, reservation_id, "reservation")
                .await?
                .ok_or_else(|| Error::from(not_found()))?;
            let guest_id = reservation
                .data
                .get("guestId")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::from(record_invalid()))?;
            let guest = self
                .record(property_id, guest_id, "guest")
                .await?
                .ok_or_else(|| Error::from(record_invalid()))?;
            let stays = self
                .records(
                    "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                     WHERE property_id=$1 AND kind='stay' \
                     AND data_json::jsonb->>'reservationId'=$2 ORDER BY id LIMIT $3",
                    property_id,
                    reservation_id,
                    MAX_SUMMARY_ROOMS,
                    "The booking has more stays than this mail can read.",
                )
                .await?;
            let room_types = self
                .records_bounded(
                    "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                     WHERE property_id=$1 AND kind='room_type' ORDER BY id LIMIT $2",
                    property_id,
                    MAX_ROOM_TYPES,
                    "The hotel has more room types than this mail can read.",
                )
                .await?;
            let accounts = self
                .records(
                    "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                     WHERE property_id=$1 AND kind='guest_account' \
                     AND data_json::jsonb->>'reservationId'=$2 ORDER BY id LIMIT $3",
                    property_id,
                    reservation_id,
                    MAX_SUMMARY_ACCOUNTS,
                    "The booking has more guest accounts than this mail can read.",
                )
                .await?;
            let entries = self
                .records_bounded(
                    "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                     WHERE property_id=$1 AND kind='entry' ORDER BY id LIMIT $2",
                    property_id,
                    MAX_SUMMARY_ENTRIES,
                    "The hotel has more folio entries than this mail can read.",
                )
                .await?;
            let refunds = self
                .records_bounded(
                    "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                     WHERE property_id=$1 AND kind='refund' ORDER BY id LIMIT $2",
                    property_id,
                    MAX_SUMMARY_ENTRIES,
                    "The hotel has more refunds than this mail can read.",
                )
                .await?;
            Ok(PmsBookingMailFacts {
                property,
                reservation,
                guest,
                room_types,
                stays,
                accounts,
                entries,
                refunds,
            })
        })
    }

    fn insert_token<'a>(
        &'a mut self,
        row: &'a PmsBookingTokenRow,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_tokens(id,property_id,reservation_id,token_hash,expires_at,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6)",
            )
            .bind(&row.id)
            .bind(&row.property_id)
            .bind(&row.reservation_id)
            .bind(&row.token_hash)
            .bind(row.expires_at)
            .bind(row.created_at)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_email<'a>(
        &'a mut self,
        row: &'a PmsBookingEmailRow,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_emails(id,property_id,reservation_id,token_id,holding_slug,kind,payload_json,next_attempt_at,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(&row.id)
            .bind(&row.property_id)
            .bind(&row.reservation_id)
            .bind(&row.token_id)
            .bind(&row.holding_slug)
            .bind(row.kind.as_str())
            .bind(&row.payload_json)
            .bind(row.next_attempt_at)
            .bind(row.created_at)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn claim_next_email<'a>(
        &'a mut self,
        lease_until: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, Option<PmsBookingEmailClaim>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "UPDATE pms_booking_emails SET state='sending',attempts=attempts+1,lease_until=$1 \
                 WHERE id=(SELECT id FROM pms_booking_emails \
                   WHERE (state='pending' OR (state='sending' AND lease_until<$2)) \
                   AND next_attempt_at<=$3 ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED) \
                 RETURNING id,property_id,reservation_id,token_id,holding_slug,kind,attempts,payload_json",
            )
            .bind(lease_until)
            .bind(now)
            .bind(now)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(PmsBookingEmailClaim {
                    id: row.try_get("id")?,
                    property_id: row.try_get("property_id")?,
                    reservation_id: row.try_get("reservation_id")?,
                    token_id: row.try_get("token_id")?,
                    holding_slug: row.try_get("holding_slug")?,
                    kind: row.try_get("kind")?,
                    attempts: i64::from(row.try_get::<i32, _>("attempts")?),
                    payload_json: row.try_get("payload_json")?,
                })
            })
            .transpose()
        })
    }

    fn renew_token<'a>(
        &'a mut self,
        token_id: &'a str,
        expires_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_booking_tokens SET expires_at=$1 WHERE id=$2")
                .bind(expires_at)
                .bind(token_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn mark_sent<'a>(&'a mut self, id: &'a str, now: i64) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_emails SET state='sent',sent_at=$1,lease_until=NULL,last_error=NULL \
                 WHERE id=$2",
            )
            .bind(now)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_retry<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        next_attempt_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_emails SET state=$1,next_attempt_at=$2,lease_until=NULL,\
                 last_error='EMAIL_DELIVERY_FAILED' WHERE id=$3",
            )
            .bind(state)
            .bind(next_attempt_at)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_blocked<'a>(
        &'a mut self,
        id: &'a str,
        code: &'a str,
        next_attempt_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_emails SET state='pending',attempts=GREATEST(0,attempts-1),\
                 lease_until=NULL,next_attempt_at=$1,last_error=$2 WHERE id=$3",
            )
            .bind(next_attempt_at)
            .bind(code)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn prune_rate_limits<'a>(
        &'a mut self,
        oldest_bucket: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("DELETE FROM pms_booking_limits WHERE bucket<$1")
                .bind(oldest_bucket)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn bump_rate_limit<'a>(
        &'a mut self,
        key_hash: &'a str,
        bucket: i64,
    ) -> PmsBoardFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "INSERT INTO pms_booking_limits(key,bucket,count) VALUES($1,$2,1) \
                 ON CONFLICT(key) DO UPDATE SET \
                 count=CASE WHEN pms_booking_limits.bucket=excluded.bucket \
                   THEN pms_booking_limits.count+1 ELSE 1 END,bucket=excluded.bucket \
                 RETURNING count",
            )
            .bind(key_hash)
            .bind(bucket)
            .fetch_one(&mut *self.connection)
            .await?;
            Ok(i64::from(row.try_get::<i32, _>("count")?))
        })
    }

    fn read_access_token<'a>(
        &'a mut self,
        token_hash: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, Option<PmsBookingTokenRef>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT property_id,reservation_id FROM pms_booking_tokens \
                 WHERE token_hash=$1 AND expires_at>$2",
            )
            .bind(token_hash)
            .bind(now)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(PmsBookingTokenRef {
                    property_id: row.try_get("property_id")?,
                    reservation_id: row.try_get("reservation_id")?,
                })
            })
            .transpose()
        })
    }
}

/// Public website reservation creation (`createPublicReservation`) persistence.
/// Every statement mirrors its retained owner plan: the Property row lock
/// (`pms_lock_property_point`), the full record read
/// (`pms_rd_booking_records`), the receipt/payment writes and reads
/// (`pms_w031`, `pms_rd_booking_payment_by_id`), the records batch
/// (`pms_w097`, the same
/// plan the import persist executes) plus the property touch (`pms_w025`),
/// and the POS owner reads (`stripe_readposbookingconnection_528`,
/// `core_readpossettingsaccounts_525`). Money-snapshot capture stays
/// composition-bound (Finance `PgFinancePmsMoneyCapture` behind the money
/// fences, per `public/money_capture.rs`): this PMS adapter holds no Finance
/// port, so a non-empty capture batch fails closed instead of quoting here;
/// composition wraps this repository and delegates that one method.
impl PmsPublicBookingRepository for PgPmsBookingMailRepository<'_> {
    fn load_locked_snapshot<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsPublicBookingSnapshot, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,name,business_date,state,config_json,version \
                 FROM pms_properties WHERE id=$1 FOR UPDATE",
            )
            .bind(property_id)
            .fetch_optional(&mut *self.connection)
            .await?
            .ok_or_else(|| Error::from(not_found()))?;
            let property = property_row(&row)?;
            let rows = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 ORDER BY id",
            )
            .bind(property_id)
            .fetch_all(&mut *self.connection)
            .await?;
            let records = rows.iter().map(record_row).collect::<Result<Vec<_>, _>>()?;
            Ok(PmsPublicBookingSnapshot { property, records })
        })
    }

    fn property_id_for_reservation<'a>(
        &'a mut self,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, String, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT property_id FROM pms_records \
                 WHERE kind='reservation' AND id=$1 LIMIT 1",
            )
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?
            .ok_or_else(|| Error::from(not_found()))?;
            let property_id: String = row.try_get("property_id")?;
            if property_id.is_empty() {
                return Err(Error::from(not_found()));
            }
            Ok(property_id)
        })
    }

    fn load_public_catalog<'a>(&'a mut self) -> PmsBoardFuture<'a, PmsBookingCatalog, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_PUBLIC_BOOKING_HOTELS` (native_read_sql.rs): open or
            // closing published hotels in name order, capped at 200. The
            // enforced purchase variant and the shadow-mode purchase probe
            // stay with composition's package mode (see w315 notes).
            let rows = sqlx::query(
                "SELECT id,name,config_json FROM pms_properties \
                 WHERE state IN ('open','closing') \
                 AND config_json::jsonb->'booking'->>'published'='true' \
                 ORDER BY name LIMIT 200",
            )
            .fetch_all(&mut *self.connection)
            .await?;
            let hotels = rows
                .iter()
                .map(|row| {
                    Ok::<_, Error>(PmsBookingCatalogRow {
                        id: row.try_get("id")?,
                        name: row.try_get("name")?,
                        config_json: row.try_get("config_json")?,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            // Retained candidate selector (`adapters/pms-booking.ts:347`):
            // publication ids referenced by published hotels' booking and
            // room-content images.
            let candidates = sqlx::query(
                "SELECT jsonb_array_elements(config_json::jsonb->'booking'->'images')->>'publicationId' AS publication_id \
                 FROM pms_properties WHERE config_json::jsonb->'booking'->>'published'='true' \
                 UNION \
                 SELECT image->>'publicationId' FROM pms_properties \
                 CROSS JOIN LATERAL jsonb_array_elements(config_json::jsonb->'booking'->'roomContent') room \
                 CROSS JOIN LATERAL jsonb_array_elements(room->'images') image \
                 WHERE config_json::jsonb->'booking'->>'published'='true'",
            )
            .fetch_all(&mut *self.connection)
            .await?;
            let ids: Vec<String> = candidates
                .iter()
                .filter_map(|row| {
                    row.try_get::<Option<String>, _>("publication_id")
                        .ok()
                        .flatten()
                })
                .filter(|id| !id.is_empty())
                .collect();
            // `RD_PMS_BOOKING_PUBLICATIONS` (Files owner read,
            // `files_wave1b.rs`): approved publications among candidates,
            // bound as one JSON array like the retained transport.
            let approved = sqlx::query(
                "SELECT id FROM attachment_publications WHERE state='approved' \
                 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb)))",
            )
            .bind(serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned()))
            .fetch_all(&mut *self.connection)
            .await?;
            let approved_publications = approved
                .iter()
                .map(|row| row.try_get::<String, _>("id").map_err(Error::from))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(PmsBookingCatalog {
                hotels,
                approved_publications,
            })
        })
    }

    fn read_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingReceipt>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT body_hash,reservation_id,response_json FROM pms_booking_receipts \
                 WHERE id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(PmsPublicBookingReceipt {
                    body_hash: row.try_get("body_hash")?,
                    reservation_id: row.try_get("reservation_id")?,
                    response_json: row.try_get("response_json")?,
                })
            })
            .transpose()
        })
    }

    fn read_pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPosConnection>, Self::Error> {
        Box::pin(async move {
            match self.pos_reads {
                PmsPosReads::Split => Err(Error::from(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_POS_UNBOUND",
                    "Point-of-sale reads must be bound by composition to the POS database.",
                ))),
                PmsPosReads::Migration => {
                    let row = sqlx::query(
                        "SELECT account_id,livemode,card_enabled,promptpay_enabled FROM pos_connections \
                         WHERE company_id=$1 AND state='ready' AND charges_enabled=true \
                         AND payouts_enabled=true",
                    )
                    .bind(company_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    row.map(|row| {
                        Ok(PmsPosConnection {
                            account_id: row.try_get("account_id")?,
                            livemode: row.try_get("livemode")?,
                            card_enabled: row.try_get("card_enabled")?,
                            promptpay_enabled: row.try_get("promptpay_enabled")?,
                        })
                    })
                    .transpose()
                }
            }
        })
    }

    fn read_pos_settings<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            match self.pos_reads {
                PmsPosReads::Split => Err(Error::from(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_POS_UNBOUND",
                    "Point-of-sale reads must be bound by composition to the POS database.",
                ))),
                PmsPosReads::Migration => {
                    let row =
                        sqlx::query("SELECT accounts_json FROM pos_settings WHERE company_id=$1")
                            .bind(company_id)
                            .fetch_optional(&mut *self.connection)
                            .await?;
                    row.map(|row| {
                        let raw: String = row.try_get("accounts_json")?;
                        serde_json::from_str(&raw).map_err(|_| Error::from(record_invalid()))
                    })
                    .transpose()
                }
            }
        })
    }

    fn persist_snapshot<'a>(
        &'a mut self,
        property: &'a PmsPropertyRow,
        initial: &'a [PmsRecord],
        records: &'a [PmsRecord],
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // The retained `persistPmsRecords` diff: records whose serialized
            // row differs from the initial snapshot, in snapshot order,
            // upserted 500 per statement through `pms_w097`.
            let initial_by_id: std::collections::HashMap<&str, String> = initial
                .iter()
                .map(|record| {
                    (
                        record.id.as_str(),
                        serde_json::to_string(record).unwrap_or_default(),
                    )
                })
                .collect();
            let changed: Vec<&PmsRecord> = records
                .iter()
                .filter(|record| {
                    initial_by_id.get(record.id.as_str()).map(String::as_str)
                        != Some(serde_json::to_string(record).unwrap_or_default().as_str())
                })
                .collect();
            for chunk in changed.chunks(500) {
                let facts: Vec<Value> = chunk
                    .iter()
                    .map(|record| {
                        serde_json::json!({
                            "id": record.id,
                            "id2": property.id,
                            "kind": record.kind,
                            "fact3": serde_json::to_string(&record.data).unwrap_or_default(),
                            "version": record.version,
                            "updatedAt": record.updated_at,
                        })
                    })
                    .collect();
                let payload =
                    serde_json::to_string(&facts).map_err(|_| Error::from(record_invalid()))?;
                let statement = crate::domain::pms_owner_write::statement(
                    "pms_w097",
                    vec![Value::String(payload)],
                )
                .map_err(Error::from)?;
                let mut sql = String::with_capacity(statement.sql.len() + 4);
                let mut ordinal = 0usize;
                for ch in statement.sql.chars() {
                    if ch == '?' {
                        ordinal += 1;
                        sql.push('$');
                        sql.push_str(&ordinal.to_string());
                    } else {
                        sql.push(ch);
                    }
                }
                let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                for value in &statement.values {
                    query = match value {
                        Value::String(text) => query.bind(text.clone()),
                        other => query.bind(other.to_string()),
                    };
                }
                query.execute(&mut *self.connection).await?;
            }
            // Retained `writePmsProperties1`: version unchanged, `updated_at = now`.
            sqlx::query("UPDATE pms_properties SET version=$1,updated_at=$2 WHERE id=$3")
                .bind(property.version)
                .bind(now)
                .bind(&property.id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn capture_money_quotes<'a>(
        &'a mut self,
        _company_id: &'a str,
        quotes: &'a [PmsMoneyQuote],
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if quotes.is_empty() {
                return Ok(());
            }
            Err(Error::from(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_MONEY_CAPTURE_UNBOUND",
                "Money snapshot capture must be bound by composition on this unit.",
            )))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        property_id: &'a str,
        body_hash: &'a str,
        reservation_id: &'a str,
        response_json: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_receipts(id,property_id,body_hash,reservation_id,created_at,response_json) \
                 VALUES($1,$2,$3,$4,$5,$6)",
            )
            .bind(key)
            .bind(property_id)
            .bind(body_hash)
            .bind(reservation_id)
            .bind(now)
            .bind(response_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_payment<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingPaymentInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,status,expires_at,created_at,updated_at,allocation_json,methods_json,clearing_account) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,'THB','payment_pending',$9,$10,$11,$12,$13,$14)",
            )
            .bind(&row.attempt_id)
            .bind(&row.property_id)
            .bind(&row.reservation_id)
            .bind(&row.company_id)
            .bind(&row.holding_slug)
            .bind(&row.account_id)
            .bind(row.livemode)
            .bind(row.amount_minor)
            .bind(row.expires_at)
            .bind(row.created_at)
            .bind(row.updated_at)
            .bind(&row.allocation_json)
            .bind(&row.methods_json)
            .bind(&row.clearing_account)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn read_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!("{PAYMENT_SELECT} WHERE id=$1")))
                .bind(attempt_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| payment_row(&row)).transpose()
        })
    }

    fn write_checkout_session<'a>(
        &'a mut self,
        attempt_id: &'a str,
        session_id: &'a str,
        checkout_url: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_booking_payments SET checkout_id=$1,checkout_url=$2,updated_at=$3 \
                 WHERE id=$4 AND checkout_id IS NULL AND status='payment_pending'",
            )
            .bind(session_id)
            .bind(checkout_url)
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn lock_payment<'a>(
        &'a mut self,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingPaymentRow>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "{PAYMENT_SELECT} WHERE id=$1 FOR UPDATE"
            )))
            .bind(attempt_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| payment_row(&row)).transpose()
        })
    }

    fn record_payment_intent<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w032`
            sqlx::query(
                "UPDATE pms_booking_payments SET payment_intent_id=$1,paid_at=COALESCE(paid_at,$2) \
                 WHERE id=$3",
            )
            .bind(payment_intent_id)
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_paid_observed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w033`
            sqlx::query(
                "UPDATE pms_booking_payments SET payment_intent_id=$1,provider_succeeded_at=COALESCE(provider_succeeded_at,$2),paid_at=$3 \
                 WHERE id=$4",
            )
            .bind(payment_intent_id)
            .bind(provider_succeeded_at)
            .bind(paid_at)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_paid_locked<'a>(
        &'a mut self,
        attempt_id: &'a str,
        payment_intent_id: Option<&'a str>,
        provider_succeeded_at: Option<i64>,
        paid_at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w034`
            sqlx::query(
                "UPDATE pms_booking_payments SET payment_intent_id=$1,provider_succeeded_at=$2,paid_at=$3 \
                 WHERE id=$4",
            )
            .bind(payment_intent_id)
            .bind(provider_succeeded_at)
            .bind(paid_at)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_allocation<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingAllocationInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w035`
            sqlx::query(
                "INSERT INTO pms_booking_allocations(id,payment_id,stay_id,guest_account_id,entry_id,amount_minor,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(&row.id)
            .bind(&row.payment_id)
            .bind(&row.stay_id)
            .bind(&row.guest_account_id)
            .bind(&row.entry_id)
            .bind(row.amount_minor)
            .bind(row.created_at)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_confirmed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w036`
            sqlx::query(
                "UPDATE pms_booking_payments SET status='confirmed',updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_payment_refund_request<'a>(
        &'a mut self,
        id: &'a str,
        attempt_id: &'a str,
        amount_minor: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w037`
            sqlx::query(
                "INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,created_at,updated_at) \
                 VALUES($1,$2,$3,'[]','Payment cannot be assigned','system:stripe','requested',$4,$5)",
            )
            .bind(id)
            .bind(attempt_id)
            .bind(amount_minor)
            .bind(now)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_settled_out<'a>(
        &'a mut self,
        attempt_id: &'a str,
        status: &'a str,
        refund_state: Option<&'a str>,
        refund_requested_at: Option<i64>,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w038`
            sqlx::query(
                "UPDATE pms_booking_payments SET status=$1,refund_state=$2,refund_requested_at=$3,updated_at=$4 \
                 WHERE id=$5",
            )
            .bind(status)
            .bind(refund_state)
            .bind(refund_requested_at)
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn read_booking_change<'a>(
        &'a mut self,
        payment_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeRow>, Self::Error> {
        Box::pin(async move {
            // `PMS_LOCK_BOOKING_CHANGE` (`native_read_sql.rs`): the retained
            // `readPmsBookingChanges3` locked read, reached through the
            // payment's `proposal_id` exactly as the TS settlement reads it;
            // only the change row is locked (`FOR UPDATE OF c`).
            let row = sqlx::query(
                "SELECT c.id,c.state,c.proposal_json,c.reservation_version \
                 FROM pms_booking_changes c \
                 JOIN pms_booking_payments p ON p.proposal_id=c.id \
                 WHERE p.id=$1 FOR UPDATE OF c",
            )
            .bind(payment_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(PmsPublicBookingChangeRow {
                    id: row.try_get("id")?,
                    state: row.try_get("state")?,
                    proposal_json: row.try_get("proposal_json")?,
                    // `reservation_version` is INTEGER; widen to the i64 fact.
                    reservation_version: i64::from(row.try_get::<i32, _>("reservation_version")?),
                })
            })
            .transpose()
        })
    }

    fn mark_booking_change<'a>(
        &'a mut self,
        change_id: &'a str,
        state: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w007`
            sqlx::query("UPDATE pms_booking_changes SET state=$1 WHERE id=$2")
                .bind(state)
                .bind(change_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn read_online_refund_sources<'a>(
        &'a mut self,
        stay_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsPublicBookingRefundSourceRow>, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_BOOKING_ALLOCATION_REFUND_ORDERED`
            // (`native_read_sql.rs`): the retained per-stay online receipt
            // sources with what prior refund requests already consumed,
            // in allocation order.
            let rows = sqlx::query(
                "SELECT a.entry_id,a.payment_id,a.amount_minor,\
                 COALESCE((SELECT SUM((part->>'amount')::bigint) \
                   FROM pms_booking_refund_requests r \
                   CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part \
                   WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) AS refunded \
                 FROM pms_booking_allocations a WHERE a.stay_id=$1 \
                 ORDER BY a.created_at,a.id",
            )
            .bind(stay_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok(PmsPublicBookingRefundSourceRow {
                        entry_id: row.try_get("entry_id")?,
                        payment_id: row.try_get("payment_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                        refunded: row.try_get("refunded")?,
                    })
                })
                .collect()
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn request_booking_refund<'a>(
        &'a mut self,
        payment_id: &'a str,
        stay_id: &'a str,
        amount_minor: i64,
        reason: &'a str,
        requested_by: &'a str,
        now: i64,
        records: &'a mut [PmsRecord],
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // Retained `requestBookingRefund` for this one traced leg, on
            // the caller's locked snapshot: lock the original payment
            // (`PMS_LOCK_BOOKING_PAYMENT_BY_ID`, as `lock_payment`), plan
            // the part against its allocations and prior requests with the
            // shared `domain::refund` rules, reserve the source receipt on
            // the snapshot records (the caller persists them), then insert
            // the request (`pms_w009`) and mark the payment (`pms_w010`).
            // A missing payment folds into the same conflict as a payment
            // that is not confirmed/cancelled, exactly as retained.
            let payment_row = sqlx::query(
                "SELECT id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,status,checkout_id,checkout_url,expires_at,refund_state,clearing_account,methods_json,created_at,provider_succeeded_at \
                 FROM pms_booking_payments WHERE id=$1 FOR UPDATE",
            )
            .bind(payment_id)
            .fetch_optional(&mut *self.connection)
            .await?
            .ok_or_else(|| {
                Error::from(conflict(
                    "PMS_REFUND_NOT_AVAILABLE",
                    "Choose a confirmed original payment",
                ))
            })?;
            let payment = refund_payment_row(&payment_row)?;
            let request_row = sqlx::query("SELECT gen_random_uuid()::text AS id")
                .fetch_one(&mut *self.connection)
                .await?;
            let request_id: String = request_row.try_get("id")?;
            let source_rows = sqlx::query(
                "SELECT stay_id,guest_account_id,entry_id,amount_minor \
                 FROM pms_booking_allocations WHERE payment_id=$1 ORDER BY stay_id",
            )
            .bind(payment_id)
            .fetch_all(&mut *self.connection)
            .await?;
            let sources: Vec<PmsRefundSource> = source_rows
                .iter()
                .map(|row| {
                    Ok::<_, Error>(PmsRefundSource {
                        stay_id: row.try_get("stay_id")?,
                        guest_account_id: row.try_get("guest_account_id")?,
                        entry_id: row.try_get("entry_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            let prior_rows = sqlx::query(
                "SELECT amount_minor,allocations_json FROM pms_booking_refund_requests \
                 WHERE payment_id=$1 ORDER BY created_at LIMIT 101",
            )
            .bind(payment_id)
            .fetch_all(&mut *self.connection)
            .await?;
            if prior_rows.len() > 100 {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "There are more refunds than this view can read.",
                )));
            }
            let previous: Vec<PmsRefundPrior> = prior_rows
                .iter()
                .map(|row| {
                    Ok::<_, Error>(PmsRefundPrior {
                        amount_minor: row.try_get("amount_minor")?,
                        allocations_json: row.try_get("allocations_json")?,
                    })
                })
                .collect::<Result<Vec<_>, Error>>()?;
            let wanted = [PmsRefundSelection {
                stay_id: stay_id.to_owned(),
                amount: amount_minor,
            }];
            let parts = plan_refund_request(
                &payment,
                None,
                &sources,
                &previous,
                &wanted,
                reason,
                requested_by,
                &request_id,
            )
            .map_err(Error::from)?;
            for part in &parts {
                let account = records
                    .iter_mut()
                    .find(|record| {
                        record.kind == "guest_account" && record.id == part.guest_account_id
                    })
                    .ok_or_else(|| Error::from(record_invalid()))?;
                reserve_refund(account, "advance", part.amount, &part.entry_id, now)
                    .map_err(Error::from)?;
            }
            let amount: i64 = parts.iter().map(|part| part.amount).sum();
            // `pms_w009`
            sqlx::query(
                "INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,'requested',$7,$7)",
            )
            .bind(&request_id)
            .bind(payment_id)
            .bind(amount)
            .bind(parts_json(&parts).map_err(Error::from)?)
            .bind(reason)
            .bind(requested_by)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            // `pms_w010`
            sqlx::query(
                "UPDATE pms_booking_payments SET refund_state='requested',refund_requested_at=$1,updated_at=$2 \
                 WHERE id=$3",
            )
            .bind(now)
            .bind(now)
            .bind(payment_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn read_attempt_receipt_response<'a>(
        &'a mut self,
        reservation_id: &'a str,
        attempt_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT response_json FROM pms_booking_receipts \
                 WHERE reservation_id=$1 AND response_json::jsonb->>'attemptId'=$2 LIMIT 1",
            )
            .bind(reservation_id)
            .bind(attempt_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            match row {
                Some(row) => Ok(row.try_get::<Option<String>, _>("response_json")?),
                None => Ok(None),
            }
        })
    }

    fn read_manage_refunds<'a>(
        &'a mut self,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<crate::application::booking::PmsManageRefundRow>, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_REFUND_BRIEF` (`native_read_sql.rs`).
            let rows = sqlx::query(
                "SELECT r.id,r.amount_minor,r.state,r.reason FROM pms_booking_refund_requests r \
                 JOIN pms_booking_payments p ON p.id=r.payment_id \
                 WHERE p.reservation_id=$1 ORDER BY r.created_at DESC",
            )
            .bind(reservation_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok(crate::application::booking::PmsManageRefundRow {
                        id: row.try_get("id")?,
                        amount_minor: row.try_get("amount_minor")?,
                        state: row.try_get("state")?,
                        reason: row.try_get("reason")?,
                    })
                })
                .collect()
        })
    }

    fn read_manage_documents<'a>(
        &'a mut self,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<crate::application::booking::PmsManageDocumentRow>, Self::Error>
    {
        Box::pin(async move {
            // `PMS_RD_BOOKING_DOCUMENTS` (`native_read_sql.rs`).
            let rows = sqlx::query(
                "SELECT id,kind,created_at FROM pms_documents WHERE property_id=$1 \
                 AND guest_account_id IN (SELECT id FROM pms_records WHERE property_id=$2 \
                 AND kind='guest_account' AND data_json::jsonb->>'reservationId'=$3) \
                 ORDER BY created_at DESC LIMIT 100",
            )
            .bind(property_id)
            .bind(property_id)
            .bind(reservation_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter()
                .map(|row| {
                    Ok(crate::application::booking::PmsManageDocumentRow {
                        id: row.try_get("id")?,
                        kind: row.try_get("kind")?,
                        created_at: row.try_get("created_at")?,
                    })
                })
                .collect()
        })
    }

    fn read_pending_change_payment<'a>(
        &'a mut self,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<crate::application::booking::PmsPendingChangePayment>, Self::Error>
    {
        Box::pin(async move {
            // `PMS_RD_CHANGE_PAYMENT_PENDING` (`native_read_sql.rs`).
            let row = sqlx::query(
                "SELECT id,expires_at FROM pms_booking_payments WHERE reservation_id=$1 \
                 AND purpose='change' AND status='payment_pending' \
                 ORDER BY created_at DESC LIMIT 1",
            )
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(crate::application::booking::PmsPendingChangePayment {
                    id: row.try_get("id")?,
                    expires_at: row.try_get("expires_at")?,
                })
            })
            .transpose()
        })
    }

    fn read_manage_rates<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND kind='rate' ORDER BY id LIMIT $2",
            )
            .bind(property_id)
            .bind(MAX_ROOM_TYPES as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > MAX_ROOM_TYPES {
                return Err(Error::from(read_limit(
                    "The hotel has more rates than this view can read.",
                )));
            }
            rows.iter().map(record_row).collect()
        })
    }

    fn read_guest_document<'a>(
        &'a mut self,
        document_id: &'a str,
        property_id: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<crate::application::booking::PmsGuestDocumentRow>, Self::Error>
    {
        Box::pin(async move {
            // `PMS_RD_GUEST_BOOKING_DOCUMENT` (`native_read_sql.rs`).
            let row = sqlx::query(
                "SELECT d.kind,d.snapshot_json,d.created_at FROM pms_documents d \
                 JOIN pms_records f ON f.id=d.guest_account_id \
                 AND f.property_id=d.property_id AND f.kind='guest_account' \
                 WHERE d.id=$1 AND d.property_id=$2 \
                 AND f.data_json::jsonb->>'reservationId'=$3 \
                 AND d.kind IN ('invoice','receipt','refund','credit_note')",
            )
            .bind(document_id)
            .bind(property_id)
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(crate::application::booking::PmsGuestDocumentRow {
                    kind: row.try_get("kind")?,
                    snapshot_json: row.try_get("snapshot_json")?,
                    created_at: row.try_get("created_at")?,
                })
            })
            .transpose()
        })
    }

    fn find_reservation_by_number_and_email<'a>(
        &'a mut self,
        number: &'a str,
        email: &'a str,
    ) -> PmsBoardFuture<'a, Option<crate::application::booking::PmsRecoveryMatch>, Self::Error>
    {
        Box::pin(async move {
            // `PMS_RD_BOOKING_RECORD_MATCH` (`native_read_sql.rs`).
            let row = sqlx::query(
                "SELECT r.id,r.property_id FROM pms_records r \
                 JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' \
                 AND g.property_id=r.property_id AND g.kind='guest' \
                 WHERE r.kind='reservation' AND r.data_json::jsonb->>'number'=$1 \
                 AND lower(g.data_json::jsonb->>'email')=lower($2) LIMIT 1",
            )
            .bind(number)
            .bind(email)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(crate::application::booking::PmsRecoveryMatch {
                    property_id: row.try_get("property_id")?,
                    reservation_id: row.try_get("id")?,
                })
            })
            .transpose()
        })
    }

    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `PMS_RD_WRITE_CONTEXT` (`native_read_sql.rs`), the retained
            // `readWriteContext` call before the confirm producer's first
            // mutation.
            sqlx::query("SELECT set_config('erpx.pms_write','on',true)")
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn read_booking_change_by_key<'a>(
        &'a mut self,
        key: &'a str,
        reservation_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsPublicBookingChangeLookup>, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_BOOKING_CHANGE` (`native_read_sql.rs`)
            let row = sqlx::query(
                "SELECT request_hash,state FROM pms_booking_changes \
                 WHERE id=$1 AND reservation_id=$2",
            )
            .bind(key)
            .bind(reservation_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok(PmsPublicBookingChangeLookup {
                    request_hash: row.try_get("request_hash")?,
                    state: row.try_get("state")?,
                })
            })
            .transpose()
        })
    }

    fn read_change_payment_id<'a>(
        &'a mut self,
        proposal_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_BOOKING_PAYMENT` (`native_read_sql.rs`)
            let row = sqlx::query("SELECT id FROM pms_booking_payments WHERE proposal_id=$1")
                .bind(proposal_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| Ok(row.try_get::<String, _>("id")?))
                .transpose()
        })
    }

    fn read_pending_booking_change<'a>(
        &'a mut self,
        reservation_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            // `PMS_RD_BOOKING_CHANGE_PENDING` (`native_read_sql.rs`)
            let row = sqlx::query(
                "SELECT id FROM pms_booking_changes WHERE reservation_id=$1 \
                 AND state='payment_pending' AND expires_at>$2 LIMIT 1",
            )
            .bind(reservation_id)
            .bind(now)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| Ok(row.try_get::<String, _>("id")?))
                .transpose()
        })
    }

    fn expire_pending_booking_changes<'a>(
        &'a mut self,
        reservation_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w002`
            sqlx::query(
                "UPDATE pms_booking_changes SET state='expired' \
                 WHERE reservation_id=$1 AND state='payment_pending' AND expires_at<=$2",
            )
            .bind(reservation_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_booking_change<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingChangeInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w003`; `reservation_version` is INTEGER (widened on read).
            let version = i32::try_from(row.reservation_version)
                .map_err(|_| Error::from(record_invalid()))?;
            sqlx::query(
                "INSERT INTO pms_booking_changes(id,property_id,reservation_id,request_hash,reservation_version,proposal_json,state,expires_at,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(&row.id)
            .bind(&row.property_id)
            .bind(&row.reservation_id)
            .bind(&row.request_hash)
            .bind(version)
            .bind(&row.proposal_json)
            .bind(&row.state)
            .bind(row.expires_at)
            .bind(row.created_at)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn insert_change_payment<'a>(
        &'a mut self,
        row: &'a PmsPublicBookingChangePaymentInsert,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w004`
            sqlx::query(
                "INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,status,expires_at,created_at,updated_at,allocation_json,methods_json,clearing_account,purpose,proposal_id) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,'THB','payment_pending',$9,$10,$11,$12,$13,$14,'change',$15)",
            )
            .bind(&row.attempt_id)
            .bind(&row.property_id)
            .bind(&row.reservation_id)
            .bind(&row.company_id)
            .bind(&row.holding_slug)
            .bind(&row.account_id)
            .bind(row.livemode)
            .bind(row.amount_minor)
            .bind(row.expires_at)
            .bind(row.created_at)
            .bind(row.updated_at)
            .bind(&row.allocation_json)
            .bind(&row.methods_json)
            .bind(&row.clearing_account)
            .bind(&row.proposal_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn read_due_booking_payment_ids<'a>(
        &'a mut self,
        pending_updated_before: i64,
        expired_expires_after: i64,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            // `SQL_BOOKING_PAYMENT_PENDING` (native_read_sql.rs): pending
            // attempts, plus expired attempts with a checkout at least
            // five minutes stale inside the trailing thirty days.
            let rows = sqlx::query(
                "SELECT id FROM pms_booking_payments WHERE status='payment_pending' \
                 OR (status='expired' AND checkout_id IS NOT NULL AND updated_at<$1 AND expires_at>$2) \
                 ORDER BY updated_at LIMIT 20",
            )
            .bind(pending_updated_before)
            .bind(expired_expires_after)
            .fetch_all(&mut *self.connection)
            .await?;
            Ok(rows
                .iter()
                .map(|row| row.try_get("id"))
                .collect::<Result<Vec<String>, _>>()?)
        })
    }

    fn read_due_booking_refund_ids<'a>(
        &'a mut self,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            // `SQL_BOOKING_PAYMENT_REFUNDS` (native_read_sql.rs).
            let rows = sqlx::query(
                "SELECT id FROM pms_booking_payments WHERE id IN \
                 (SELECT payment_id FROM pms_booking_refund_requests \
                  WHERE state IN ('approved','processing','requires_action')) \
                 ORDER BY updated_at LIMIT 20",
            )
            .fetch_all(&mut *self.connection)
            .await?;
            Ok(rows
                .iter()
                .map(|row| row.try_get("id"))
                .collect::<Result<Vec<String>, _>>()?)
        })
    }

    fn mark_payment_drained<'a>(
        &'a mut self,
        attempt_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w039`
            sqlx::query(
                "UPDATE pms_booking_payments SET last_error=NULL,updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn mark_payment_drain_failed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        code: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w040`
            sqlx::query("UPDATE pms_booking_payments SET last_error=$1,updated_at=$2 WHERE id=$3")
                .bind(code)
                .bind(now)
                .bind(attempt_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn mark_refund_drain_failed<'a>(
        &'a mut self,
        attempt_id: &'a str,
        code: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // `pms_w041`
            sqlx::query(
                "UPDATE pms_booking_refund_requests SET last_error=$1,updated_at=$2 \
                 WHERE payment_id=$3 AND state IN ('approved','processing','requires_action')",
            )
            .bind(code)
            .bind(now)
            .bind(attempt_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}

/// Queue a retained private link on the caller's connection. Convenience for
/// composition; the same behavior is available through the repository trait.
#[allow(clippy::too_many_arguments)]
pub async fn queue_booking_mail_on_postgres<C>(
    connection: &mut PgConnection,
    cipher: &C,
    config: &crate::application::booking::PmsBookingMailConfig,
    property_id: &str,
    reservation_id: &str,
    holding_slug: &str,
    kind: PmsBookingMailKind,
    token_id: &str,
    email_id: &str,
    now: i64,
) -> Result<PmsBookingQueuedMail, Error>
where
    C: crate::application::booking::PmsBookingMailCipher + ?Sized,
{
    let mut repository = PgPmsBookingMailRepository::new(connection);
    crate::application::booking::queue_booking_mail(
        &mut repository,
        cipher,
        config,
        property_id,
        reservation_id,
        holding_slug,
        kind,
        token_id,
        email_id,
        now,
    )
    .await
}

/// One retained `pmsWork` delivery turn over the caller's connection.
///
/// Composition mounts this from the Holding jobs runtime with the current
/// purchase guard, the Resend transport, the at-rest cipher and the pinned
/// clock. The turn returns the claim outcomes; it never retries the whole turn
/// or invents a provider result.
#[allow(clippy::too_many_arguments)]
pub async fn drain_booking_mail_turn<P, G, C>(
    connection: &mut PgConnection,
    provider: &P,
    guard: &G,
    cipher: &C,
    configured: bool,
    now: i64,
) -> Result<crate::application::booking::PmsBookingDeliveryReport, Error>
where
    P: crate::application::booking::PmsBookingMailProvider + ?Sized,
    G: crate::application::booking::PmsBookingPurchaseGuard + ?Sized,
    C: crate::application::booking::PmsBookingMailCipher + ?Sized,
{
    let mut repository = PgPmsBookingMailRepository::new(connection);
    crate::application::booking::deliver_booking_emails(
        &mut repository,
        provider,
        guard,
        cipher,
        configured,
        now,
    )
    .await
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::application::booking::{
        PmsBookingMailCipher, PmsBookingMailConfig, PmsBookingPurchaseGuard,
        authorize_booking_link, booking_rate_limit, deliver_booking_emails, queue_booking_mail,
    };
    use crate::application::room_board::PmsBoardFuture;
    use crate::domain::booking::{
        PmsBookingLinkKind, TOKEN_TTL_MS, booking_link_token, booking_token_hash,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;
    use sqlx::Row;
    use std::sync::Mutex;

    fn pos_error_code(error: Error) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(_) => "PERSISTENCE",
        }
    }

    struct ReverseCipher;
    impl PmsBookingMailCipher for ReverseCipher {
        fn protect(&self, _mail_id: &str, plaintext: &str) -> Result<String, BusinessError> {
            // The database enforces valid JSON on `payload_json`; the real
            // composition cipher seals the plaintext into a JSON envelope too.
            Ok(json!({"sealed": plaintext.chars().rev().collect::<String>()}).to_string())
        }
        fn unprotect(&self, _mail_id: &str, sealed: &str) -> Result<String, BusinessError> {
            let value: Value = serde_json::from_str(sealed).map_err(|_| record_invalid())?;
            value
                .get("sealed")
                .and_then(Value::as_str)
                .map(|plain| plain.chars().rev().collect())
                .ok_or_else(record_invalid)
        }
    }

    struct NoopGuard;
    impl PmsBookingPurchaseGuard for NoopGuard {
        fn require_history<'a>(
            &'a self,
            _property_id: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    struct RecordingProvider(Mutex<Vec<(String, String)>>);
    impl crate::application::booking::PmsBookingMailProvider for RecordingProvider {
        fn send<'a>(
            &'a self,
            idempotency_key: &'a str,
            body: &'a str,
        ) -> PmsBoardFuture<'a, (), BusinessError> {
            self.0
                .lock()
                .unwrap()
                .push((idempotency_key.to_owned(), body.to_owned()));
            Box::pin(async { Ok(()) })
        }
    }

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

    fn config_json() -> String {
        json!({
            "country": "TH",
            "currency": "THB",
            "minorUnit": 2,
            "timezone": "Asia/Bangkok",
            "checkIn": "14:00",
            "checkOut": "12:00",
            "accounts": {"cash": "cash"},
            "booking": {
                "address": "1 River Road",
                "contactEmail": "stay@example.com",
                "contactPhone": "+66 2 000 0000"
            }
        })
        .to_string()
    }

    async fn seed(pool: &DatabasePool) {
        migrate(pool).await;
        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) \
             VALUES('property','company','branch','Riverside','2026-11-04','open',$1,1,'maker',1)",
        )
        .bind(config_json())
        .execute(pool.raw())
        .await
        .unwrap();
        for (id, kind, data) in [
            (
                "reservation-1",
                "reservation",
                json!({"number": "BK-1", "state": "confirmed", "guestId": "guest-1", "bookingPolicy": {"deadline": 9000, "text": "Free cancellation"}}),
            ),
            (
                "guest-1",
                "guest",
                json!({"name": "Ada", "email": "ada@example.com"}),
            ),
            (
                "type-1",
                "room_type",
                json!({"name": "Deluxe", "capacity": 2}),
            ),
            (
                "stay-1",
                "stay",
                json!({"reservationId": "reservation-1", "typeId": "type-1", "rateId": "rate-1", "guestAccountId": "account-1", "arrival": "2026-11-10", "departure": "2026-11-11", "adults": 2, "childAges": [], "state": "reserved", "prices": [{"total": 1000}]}),
            ),
            (
                "account-1",
                "guest_account",
                json!({"reservationId": "reservation-1", "advance": 0, "due": 1000}),
            ),
        ] {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,'property',$2,$3,1,1)",
            )
            .bind(id)
            .bind(kind)
            .bind(data.to_string())
            .execute(pool.raw())
            .await
            .unwrap();
        }
    }

    async fn email_state(
        pool: &DatabasePool,
        id: &str,
    ) -> (String, i64, Option<i64>, Option<String>) {
        let row = sqlx::query(
            "SELECT state,attempts,lease_until,last_error FROM pms_booking_emails WHERE id=$1",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        (
            row.get("state"),
            i64::from(row.get::<i32, _>("attempts")),
            row.get("lease_until"),
            row.get("last_error"),
        )
    }

    #[tokio::test]
    async fn booking_mail_postgres_lifecycle() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping booking_mail_postgres_lifecycle: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            let config = PmsBookingMailConfig::new(
                "secret".into(),
                "stay@example.com".into(),
                "https://console-dev-erpx.jesadakorn.com".into(),
            );
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut repository = PgPmsBookingMailRepository::new(&mut connection);

            let queued = queue_booking_mail(
                &mut repository,
                &ReverseCipher,
                &config,
                "property",
                "reservation-1",
                "acme",
                PmsBookingMailKind::Confirmation,
                "token-1",
                "mail-1",
                1_000,
            )
            .await
            .unwrap();
            assert_eq!(queued.expires_at, 1_000 + TOKEN_TTL_MS);
            assert_eq!(
                queued.token,
                booking_link_token("secret", PmsBookingLinkKind::Access, "token-1")
            );

            let token_row = sqlx::query(
                "SELECT token_hash,expires_at FROM pms_booking_tokens WHERE id='token-1'",
            )
            .fetch_one(&mut *repository.connection)
            .await
            .unwrap();
            assert_eq!(
                token_row.get::<String, _>("token_hash"),
                booking_token_hash(&queued.token)
            );
            assert_eq!(token_row.get::<i64, _>("expires_at"), queued.expires_at);

            let reference =
                authorize_booking_link(&mut repository, &NoopGuard, &queued.token, 1_000)
                    .await
                    .unwrap();
            assert_eq!(reference.property_id, "property");
            assert_eq!(reference.reservation_id, "reservation-1");
            assert!(
                authorize_booking_link(
                    &mut repository,
                    &NoopGuard,
                    &queued.token,
                    1_000 + TOKEN_TTL_MS
                )
                .await
                .is_err()
            );

            // First claim takes the lease and increments attempts.
            let claim = repository
                .claim_next_email(121_000, 1_000)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claim.id, "mail-1");
            assert_eq!(claim.attempts, 1);
            assert_eq!(email_state(&pool, "mail-1").await.0, "sending");
            // A live lease is never stolen and next_attempt_at has not arrived.
            assert!(
                repository
                    .claim_next_email(121_000, 1_000)
                    .await
                    .unwrap()
                    .is_none()
            );

            // Package refusal returns the mail to pending without consuming the attempt.
            repository
                .mark_blocked("mail-1", "PACKAGE_REQUIRED", 61_000)
                .await
                .unwrap();
            let (state, attempts, lease, error) = email_state(&pool, "mail-1").await;
            assert_eq!((state.as_str(), attempts, lease), ("pending", 0, None));
            assert_eq!(error.as_deref(), Some("PACKAGE_REQUIRED"));

            // A due retry is claimed again, then a hard failure consumes the attempt.
            let claim = repository
                .claim_next_email(121_000, 61_000)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claim.attempts, 1);
            repository
                .mark_retry("mail-1", "pending", 63_000)
                .await
                .unwrap();
            let (state, attempts, lease, error) = email_state(&pool, "mail-1").await;
            assert_eq!((state.as_str(), attempts, lease), ("pending", 1, None));
            assert_eq!(error.as_deref(), Some("EMAIL_DELIVERY_FAILED"));

            // Successful delivery marks the row sent and clears the lease.
            let claim = repository
                .claim_next_email(163_000, 63_000)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(claim.attempts, 2);
            repository.mark_sent("mail-1", 63_000).await.unwrap();
            let (state, attempts, lease, error) = email_state(&pool, "mail-1").await;
            assert_eq!(
                (state.as_str(), attempts, lease, error),
                ("sent", 2, None, None)
            );
            assert!(
                repository
                    .claim_next_email(163_000, 63_000)
                    .await
                    .unwrap()
                    .is_none()
            );

            // The bounded worker turn renews the link and settles the mail.
            let second = queue_booking_mail(
                &mut repository,
                &ReverseCipher,
                &config,
                "property",
                "reservation-1",
                "acme",
                PmsBookingMailKind::Cancellation,
                "token-2",
                "mail-2",
                70_000,
            )
            .await
            .unwrap();
            let provider = RecordingProvider(Mutex::new(Vec::new()));
            let report = deliver_booking_emails(
                &mut repository,
                &provider,
                &NoopGuard,
                &ReverseCipher,
                true,
                70_000,
            )
            .await
            .unwrap();
            assert_eq!(report.sent, 1);
            {
                let calls = provider.0.lock().unwrap();
                assert_eq!(calls[0].0, "pms-booking-mail-2");
                assert!(calls[0].1.contains(&second.token));
            }
            let renewed =
                sqlx::query("SELECT expires_at FROM pms_booking_tokens WHERE id='token-2'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(renewed.get::<i64, _>("expires_at"), 70_000 + TOKEN_TTL_MS);

            // Public request bucket: three allowed, the fourth refused, stale pruned.
            for _ in 0..3 {
                booking_rate_limit(&mut repository, "ip:1.2.3.4", Some(3), 1_000)
                    .await
                    .unwrap();
            }
            assert_eq!(
                match booking_rate_limit(&mut repository, "ip:1.2.3.4", Some(3), 1_000)
                    .await
                    .unwrap_err()
                {
                    PgTransactionError::Business(error) => error.code,
                    PgTransactionError::Persistence(_) => "PERSISTENCE",
                },
                "PMS_RATE_LIMIT"
            );
            sqlx::query("INSERT INTO pms_booking_limits(key,bucket,count) VALUES('stale',-5,4)")
                .execute(pool.raw())
                .await
                .unwrap();
            repository.prune_rate_limits(0).await.unwrap();
            let remaining: i64 = sqlx::query_scalar("SELECT count(*) FROM pms_booking_limits")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(remaining, 1);
        })
        .await;
    }

    #[tokio::test]
    async fn public_booking_postgres_round_trip() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping public_booking_postgres_round_trip: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        use crate::domain::room_board::PmsRecord;
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut repository = PgPmsBookingMailRepository::new_migration(&mut connection);

            // Locked snapshot: the seeded property and every record.
            let snapshot = repository.load_locked_snapshot("property").await.unwrap();
            assert_eq!(snapshot.property.id, "property");
            assert_eq!(snapshot.records.len(), 5);
            assert!(repository.load_locked_snapshot("missing").await.is_err());

            // Receipt insert/read, including a null response body.
            repository
                .insert_receipt("key-1", "property", "digest-1", "reservation-1", "{\"ok\":true}", 10)
                .await
                .unwrap();
            let receipt = repository.read_receipt("key-1").await.unwrap().unwrap();
            assert_eq!(receipt.body_hash, "digest-1");
            assert_eq!(receipt.reservation_id, "reservation-1");
            assert_eq!(receipt.response_json.as_deref(), Some("{\"ok\":true}"));
            sqlx::query(
                "INSERT INTO pms_booking_receipts(id,property_id,body_hash,reservation_id,created_at,response_json) \
                 VALUES('key-null','property','digest-2','reservation-1',11,NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let null_receipt = repository
                .read_receipt("key-null")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(null_receipt.response_json, None);
            assert!(repository.read_receipt("key-absent").await.unwrap().is_none());

            // Persist diff: one changed record, one new record, property touch.
            let mut records = snapshot.records.clone();
            records[0].data["state"] = json!("checked_in");
            records.push(PmsRecord {
                id: "guest-2".into(),
                kind: "guest".into(),
                version: 1,
                updated_at: 20,
                data: json!({"name": "Bo", "email": "bo@example.com"}),
            });
            repository
                .persist_snapshot(&snapshot.property, &snapshot.records, &records, 20)
                .await
                .unwrap();
            let reloaded = repository.load_locked_snapshot("property").await.unwrap();
            assert_eq!(reloaded.records.len(), 6);
            let changed = reloaded
                .records
                .iter()
                .find(|record| record.id == records[0].id)
                .unwrap();
            assert_eq!(changed.data["state"], json!("checked_in"));
            assert_eq!(changed.version, records[0].version);
            let touched: i64 = sqlx::query_scalar("SELECT updated_at FROM pms_properties WHERE id='property'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(touched, 20);

            // Payment attempt insert/read and the guarded checkout write.
            repository
                .insert_payment(&crate::application::booking::PmsPublicBookingPaymentInsert {
                    attempt_id: "attempt-1".into(),
                    property_id: "property".into(),
                    reservation_id: "reservation-1".into(),
                    company_id: "company".into(),
                    holding_slug: "acme".into(),
                    account_id: "acct_1".into(),
                    livemode: false,
                    amount_minor: 500,
                    expires_at: 9_999,
                    created_at: 20,
                    updated_at: 20,
                    allocation_json: "[]".into(),
                    methods_json: "[\"card\"]".into(),
                    clearing_account: None,
                })
                .await
                .unwrap();
            let payment = repository.read_payment("attempt-1").await.unwrap().unwrap();
            assert_eq!(payment.status, "payment_pending");
            assert_eq!(payment.amount_minor, 500);
            assert_eq!(payment.checkout_id, None);
            repository
                .write_checkout_session("attempt-1", "cs_1", "https://checkout.stripe.com/c/pay/1", 30)
                .await
                .unwrap();
            // The retained guard keeps the first session on a second write.
            repository
                .write_checkout_session("attempt-1", "cs_2", "https://checkout.stripe.com/c/pay/2", 31)
                .await
                .unwrap();
            let payment = repository.read_payment("attempt-1").await.unwrap().unwrap();
            assert_eq!(payment.checkout_id.as_deref(), Some("cs_1"));
            assert_eq!(payment.checkout_url.as_deref(), Some("https://checkout.stripe.com/c/pay/1"));
            assert!(repository.read_payment("attempt-absent").await.unwrap().is_none());

            // Booking-payment drain selection and marks (`pms_w039`-`pms_w041`):
            // the pending attempt is due, no refund request is open, and
            // the failure/drained marks rotate `last_error`/`updated_at`.
            assert_eq!(
                repository.read_due_booking_payment_ids(0, 0).await.unwrap(),
                vec!["attempt-1".to_owned()]
            );
            assert!(repository.read_due_booking_refund_ids().await.unwrap().is_empty());
            repository
                .mark_payment_drain_failed("attempt-1", "PMS_PAYMENT_MISMATCH", 40)
                .await
                .unwrap();
            repository
                .mark_refund_drain_failed("attempt-1", "PMS_PAYMENT_MISMATCH", 40)
                .await
                .unwrap();
            let failed: Option<String> =
                sqlx::query_scalar("SELECT last_error FROM pms_booking_payments WHERE id='attempt-1'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(failed.as_deref(), Some("PMS_PAYMENT_MISMATCH"));
            repository.mark_payment_drained("attempt-1", 50).await.unwrap();
            let cleared: Option<String> =
                sqlx::query_scalar("SELECT last_error FROM pms_booking_payments WHERE id='attempt-1'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(cleared, None);
            let drained_at: i64 =
                sqlx::query_scalar("SELECT updated_at FROM pms_booking_payments WHERE id='attempt-1'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(drained_at, 50);

            sqlx::query(
                "INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state) \
                 VALUES('company','acct_legacy',false,true,true,true,false,'ready')",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query("INSERT INTO pos_settings(company_id,accounts_json) VALUES('company',$1)")
                .bind("{\"stripe\":\"acct_legacy\"}")
                .execute(pool.raw())
                .await
                .unwrap();
            let connection = repository
                .read_pos_connection("company")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(connection.account_id, "acct_legacy");
            assert!(!connection.livemode);
            assert!(connection.card_enabled);
            assert!(!connection.promptpay_enabled);
            assert_eq!(
                repository.read_pos_settings("company").await.unwrap(),
                Some(json!({"stripe": "acct_legacy"}))
            );
            let mut split = PgPmsBookingMailRepository::new(repository.connection_mut());
            assert_eq!(
                pos_error_code(split.read_pos_connection("company").await.unwrap_err()),
                "PMS_POS_UNBOUND"
            );
            assert_eq!(
                pos_error_code(split.read_pos_settings("company").await.unwrap_err()),
                "PMS_POS_UNBOUND"
            );
            drop(split);
            assert!(
                repository
                    .read_pos_connection("absent-company")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                repository
                    .read_pos_settings("absent-company")
                    .await
                    .unwrap()
                    .is_none()
            );
            repository
                .capture_money_quotes("company", &[])
                .await
                .unwrap();
            let error = repository
                .capture_money_quotes(
                    "company",
                    &[crate::domain::money_capture::PmsMoneyQuote {
                        source_type: "pms_booking_payment".into(),
                        source_id: "attempt-1".into(),
                        amount_kind: "requested".into(),
                        transaction_date: "2026-11-04".into(),
                        currency: "THB".into(),
                        currency_scale: Some(2),
                        amount_units: 500,
                    }],
                )
                .await
                .unwrap_err();
            assert_eq!(
                match error {
                    PgTransactionError::Business(error) => error.code,
                    PgTransactionError::Persistence(_) => "PERSISTENCE",
                },
                "PMS_MONEY_CAPTURE_UNBOUND"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn pos_reads_split_suppresses_seeded_legacy_rows() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!(
                "skipping pos_reads_split_suppresses_seeded_legacy_rows: ERPX_TEST_ADMIN_URL absent"
            );
            return;
        }
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            sqlx::query(
                "INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state) \
                 VALUES('company','acct_ready',false,true,true,true,true,'ready')",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,state) \
                 VALUES('company-disabled','acct_disabled',false,false,true,true,true,'ready')",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query("INSERT INTO pos_settings(company_id,accounts_json) VALUES('company',$1)")
                .bind("{\"stripe\":\"acct_ready\"}")
                .execute(pool.raw())
                .await
                .unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut migration = PgPmsBookingMailRepository::new_migration(&mut connection);
            let ready = migration
                .read_pos_connection("company")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(ready.account_id, "acct_ready");
            assert!(!ready.livemode);
            assert!(ready.card_enabled);
            assert!(ready.promptpay_enabled);
            assert_eq!(
                migration.read_pos_settings("company").await.unwrap(),
                Some(json!({"stripe": "acct_ready"}))
            );
            assert!(
                migration
                    .read_pos_connection("company-disabled")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                migration
                    .read_pos_connection("absent-company")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                migration
                    .read_pos_settings("absent-company")
                    .await
                    .unwrap()
                    .is_none()
            );
            drop(migration);
            let mut split = PgPmsBookingMailRepository::new(&mut connection);
            assert_eq!(
                pos_error_code(split.read_pos_connection("company").await.unwrap_err()),
                "PMS_POS_UNBOUND"
            );
            assert_eq!(
                pos_error_code(split.read_pos_settings("company").await.unwrap_err()),
                "PMS_POS_UNBOUND"
            );
            assert_eq!(
                pos_error_code(
                    split.read_pos_connection("absent-company").await.unwrap_err()
                ),
                "PMS_POS_UNBOUND"
            );
        })
        .await;
    }
}
