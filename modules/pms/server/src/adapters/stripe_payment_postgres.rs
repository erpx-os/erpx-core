//! PostgreSQL adapter for native PMS counter-Stripe payments.
//!
//! Writes reuse the retained owner-write SQL (`pms_w049`–`pms_w073`, see
//! `domain::pms_owner_write`) on the caller-owned connection; reads reuse
//! the retained native read plans (`pms_rd_stripe_payment_*`,
//! `pms_rd_stripe_pending`, `pms_rd_stripe_refund_queue`,
//! `pms_rd_stripe_refunds`). This adapter never commits, calls a provider
//! or mints authority.
use crate::application::room_board::PmsBoardFuture;
use crate::application::stripe_payment::{
    CounterFinanceRow, CounterPaymentRepository, CounterPropertyFacts, CounterPurchaseGuard,
};
use crate::domain::refund::{conflict, record_invalid_for_adapter, unavailable};
use crate::domain::room_board::PmsRecord;
use crate::domain::stay_room::PmsStayRoomEntitlement;
use crate::domain::stripe_payment::CounterPaymentRow;
use crate::domain::stripe_refund::provider_unavailable;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;

type Error = PgTransactionError<BusinessError>;

const PAYMENT_COLUMNS: &str = "id,request_hash,property_id,guest_account_id,company_id,account_id,livemode,kind,amount_minor,payer_email,provider_id,qr_data,state,expires_at,entry_id,refund_state,refund_amount_minor,refund_reason,refund_requested_by,refund_id,clearing_account,provider_succeeded_at,refund_reserved,refund_liability_posted,refund_generation,refund_approved_by,created_by,created_at";
const MAX_RECEIPT_ENTRIES: usize = 10_000;

pub const COUNTER_PAYMENT_COLUMNS: &str = PAYMENT_COLUMNS;

fn record_invalid() -> BusinessError {
    record_invalid_for_adapter()
}

fn payment_row(row: &PgRow) -> Result<CounterPaymentRow, Error> {
    Ok(CounterPaymentRow {
        id: row.try_get("id")?,
        request_hash: row.try_get("request_hash")?,
        property_id: row.try_get("property_id")?,
        guest_account_id: row.try_get("guest_account_id")?,
        company_id: row.try_get("company_id")?,
        account_id: row.try_get("account_id")?,
        livemode: row.try_get("livemode")?,
        kind: row.try_get("kind")?,
        amount_minor: row.try_get("amount_minor")?,
        payer_email: row.try_get("payer_email")?,
        provider_id: row.try_get("provider_id")?,
        qr_data: row.try_get("qr_data")?,
        state: row.try_get("state")?,
        expires_at: row.try_get("expires_at")?,
        entry_id: row.try_get("entry_id")?,
        refund_state: row.try_get("refund_state")?,
        refund_amount_minor: row.try_get("refund_amount_minor")?,
        refund_reason: row.try_get("refund_reason")?,
        refund_requested_by: row.try_get("refund_requested_by")?,
        refund_id: row.try_get("refund_id")?,
        clearing_account: row.try_get("clearing_account")?,
        provider_succeeded_at: row.try_get("provider_succeeded_at")?,
        refund_reserved: row.try_get("refund_reserved")?,
        refund_liability_posted: row.try_get("refund_liability_posted")?,
        refund_generation: row.try_get("refund_generation")?,
        refund_approved_by: row.try_get("refund_approved_by")?,
        refund_reason_text: None,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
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

fn text<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.get(key).and_then(Value::as_str)
}
fn int(data: &Value, key: &str) -> i64 {
    data.get(key).and_then(Value::as_i64).unwrap_or(0)
}
fn funding(data: &Value) -> Vec<(String, i64)> {
    data.get("funding")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| {
                    Some((
                        part.get("entryId")?.as_str()?.to_owned(),
                        part.get("amount")?.as_i64()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}
fn subtract(map: &mut Vec<(String, i64)>, parts: &[(String, i64)]) {
    for (entry_id, amount) in parts {
        match map.iter_mut().find(|(id, _)| id == entry_id) {
            Some((_, budget)) => *budget -= amount,
            None => map.push((entry_id.clone(), -*amount)),
        }
    }
}

/// TS `availableReceiptSources(...)[entry]` over entry records (same rules
/// as the counter-refund approval adapter; Finance credit release stays
/// composition-bound and fails closed by understating the remainder).
fn remaining_from(
    entries: &[PmsRecord],
    refund_pocket: &HashMap<String, String>,
    pocket: &str,
    entry_id: &str,
) -> i64 {
    let mut advance: Vec<(String, i64)> = Vec::new();
    let mut deposit: Vec<(String, i64)> = Vec::new();
    for entry in entries {
        let data = &entry.data;
        if text(data, "kind") == Some("payment")
            && text(data, "reference") != Some("deposit-application")
        {
            advance.push((entry.id.clone(), int(data, "total")));
        }
        if text(data, "kind") == Some("deposit") {
            deposit.push((entry.id.clone(), int(data, "total")));
        }
    }
    for entry in entries {
        let data = &entry.data;
        if text(data, "reference") == Some("deposit-application") {
            subtract(&mut deposit, &funding(data));
        } else if text(data, "description") == Some("payment.refund_liability")
            || (text(data, "kind") == Some("refund")
                && text(data, "description") != Some("payment.refund_settle"))
        {
            let pocket = text(data, "refundPocket")
                .map(str::to_owned)
                .or_else(|| text(data, "originalId").and_then(|id| refund_pocket.get(id).cloned()))
                .unwrap_or_else(|| "advance".into());
            let parts = funding(data);
            if pocket == "deposit" {
                subtract(&mut deposit, &parts);
            } else {
                subtract(&mut advance, &parts);
            }
        } else if text(data, "kind") == Some("allocation")
            && text(data, "description") == Some("Allocate advance payment")
        {
            let parts = funding(data);
            if !parts.is_empty() {
                subtract(&mut advance, &parts);
            } else {
                let mut remaining = int(data, "total");
                for (_, budget) in advance.iter_mut() {
                    if remaining == 0 {
                        break;
                    }
                    let used = remaining.min((*budget).max(0));
                    *budget -= used;
                    remaining -= used;
                }
            }
        }
    }
    let budget = if pocket == "deposit" {
        &deposit
    } else {
        &advance
    };
    budget
        .iter()
        .find(|(id, _)| id == entry_id)
        .map(|(_, amount)| *amount)
        .filter(|amount| *amount > 0)
        .unwrap_or(0)
}

/// PMS-owned counter-Stripe repository bound to one caller connection.
pub struct PgPmsCounterPaymentRepository<'a> {
    connection: &'a mut PgConnection,
    pos_reads: PmsCounterPosReads,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PmsCounterPosReads {
    Split,
    Migration,
}

impl<'a> PgPmsCounterPaymentRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            pos_reads: PmsCounterPosReads::Split,
        }
    }

    pub fn new_migration(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            pos_reads: PmsCounterPosReads::Migration,
        }
    }

    /// Caller-unit connection for a composition-bound effect port (the
    /// Finance money capture) that must run on this same unit; the
    /// adapter itself still issues no statement through it.
    pub fn connection_mut(&mut self) -> &mut PgConnection {
        self.connection
    }
    async fn one(&mut self, sql: &str, id: &str) -> Result<Option<CounterPaymentRow>, Error> {
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .bind(id)
            .fetch_optional(&mut *self.connection)
            .await?;
        row.as_ref().map(payment_row).transpose()
    }
    #[allow(dead_code)]
    async fn exec(&mut self, sql: &str) -> Result<(), Error> {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

impl CounterPaymentRepository for PgPmsCounterPaymentRepository<'_> {
    type Error = Error;

    fn by_key<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query("SELECT id,request_hash FROM pms_stripe_payments WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref()
                .map(|row| Ok((row.try_get("id")?, row.try_get("request_hash")?)))
                .transpose()
        })
    }

    fn property<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPropertyFacts>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT id,company_id,branch_id,business_date,state,config_json,version FROM pms_properties WHERE id=$1",
            )
            .bind(property_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            match row {
                None => Ok(None),
                Some(row) => {
                    let raw: String = row.try_get("config_json")?;
                    let config: Value =
                        serde_json::from_str(&raw).map_err(|_| Error::from(record_invalid()))?;
                    let online_approved = config
                        .get("onlineAccounting")
                        .and_then(|v| v.get("approvedBy"))
                        .and_then(Value::as_str)
                        .is_some_and(|v| !v.is_empty());
                    Ok(Some(CounterPropertyFacts {
                        id: row.try_get("id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        state: row.try_get("state")?,
                        currency: config
                            .get("currency")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        business_date: row.try_get("business_date")?,
                        version: row.try_get("version")?,
                        online_approved,
                        tax_bps: config.get("taxBps").and_then(Value::as_i64).unwrap_or(0),
                        advance_tax: config
                            .get("advanceTax")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        edc_account: config
                            .get("accounts")
                            .and_then(|v| v.get("edc"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    }))
                }
            }
        })
    }

    fn guest_state<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT data_json::jsonb->>'state' AS state FROM pms_records WHERE property_id=$1 AND id=$2 AND kind='guest_account'",
            )
            .bind(property_id)
            .bind(guest_account_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref()
                .map(|row| row.try_get("state").map_err(Error::from))
                .transpose()
        })
    }

    fn pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, bool)>, Self::Error> {
        Box::pin(async move {
            match self.pos_reads {
                PmsCounterPosReads::Split => Ok(None),
                PmsCounterPosReads::Migration => {
                    let row = sqlx::query(
                        "SELECT account_id,livemode FROM pos_connections WHERE company_id=$1 AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'",
                    )
                    .bind(company_id)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                    row.as_ref()
                        .map(|row| Ok((row.try_get("account_id")?, row.try_get("livemode")?)))
                        .transpose()
                }
            }
        })
    }

    fn pos_clearing<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            match self.pos_reads {
                PmsCounterPosReads::Split => Ok(None),
                PmsCounterPosReads::Migration => {
                    let row =
                        sqlx::query("SELECT accounts_json FROM pos_settings WHERE company_id=$1")
                            .bind(company_id)
                            .fetch_optional(&mut *self.connection)
                            .await?;
                    match row {
                        None => Ok(None),
                        Some(row) => {
                            let raw: String = row.try_get("accounts_json")?;
                            let parsed: Value = serde_json::from_str(&raw)
                                .map_err(|_| Error::from(record_invalid()))?;
                            Ok(parsed
                                .get("stripe")
                                .and_then(Value::as_str)
                                .filter(|value| !value.is_empty())
                                .map(str::to_owned))
                        }
                    }
                }
            }
        })
    }

    fn insert_payment<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // pms_w049
            sqlx::query(
                "INSERT INTO pms_stripe_payments(id,request_hash,property_id,guest_account_id,company_id,account_id,livemode,kind,amount_minor,payer_email,state,expires_at,created_by,created_at,updated_at,clearing_account) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'requested',$11,$12,$13,$14,$15)",
            )
            .bind(&row.id).bind(&row.request_hash).bind(&row.property_id).bind(&row.guest_account_id)
            .bind(&row.company_id).bind(&row.account_id).bind(row.livemode).bind(&row.kind)
            .bind(row.amount_minor).bind(&row.payer_email).bind(row.expires_at)
            .bind(&row.created_by).bind(row.created_at).bind(row.created_at)
            .bind(&row.clearing_account)
            .execute(&mut *self.connection).await?;
            Ok(())
        })
    }

    fn by_id<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        Box::pin(async move {
            self.one(
                &format!("SELECT {PAYMENT_COLUMNS} FROM pms_stripe_payments WHERE id=$1"),
                id,
            )
            .await
        })
    }
    fn by_id_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                "SELECT {PAYMENT_COLUMNS} FROM pms_stripe_payments WHERE id=$1 AND company_id=$2"
            )))
            .bind(id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(payment_row).transpose()
        })
    }
    fn bind_qr<'a>(
        &'a mut self,
        id: &'a str,
        provider_id: &'a str,
        qr: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET provider_id=$1,qr_data=$2,state='pending',updated_at=$3 WHERE id=$4 AND state='requested'")
                .bind(provider_id).bind(qr).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn mark_received<'a>(
        &'a mut self,
        id: &'a str,
        at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_stripe_payments SET received_at=COALESCE(received_at,$1) WHERE id=$2",
            )
            .bind(at)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn mark_succeeded_at<'a>(
        &'a mut self,
        id: &'a str,
        at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET received_at=COALESCE(received_at,$1),provider_succeeded_at=COALESCE(provider_succeeded_at,$2) WHERE id=$3")
                .bind(at).bind(at).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn property_of<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT property_id FROM pms_stripe_payments WHERE id=$1 AND company_id=$2",
            )
            .bind(id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref()
                .map(|row| row.try_get("property_id").map_err(Error::from))
                .transpose()
        })
    }
    fn locked<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        Box::pin(async move {
            self.one(
                &format!(
                    "SELECT {PAYMENT_COLUMNS} FROM pms_stripe_payments WHERE id=$1 FOR UPDATE"
                ),
                id,
            )
            .await
        })
    }
    fn locked_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT {PAYMENT_COLUMNS} FROM pms_stripe_payments WHERE id=$1 AND company_id=$2 FOR UPDATE")))
                .bind(id).bind(company_id).fetch_optional(&mut *self.connection).await?;
            row.as_ref().map(payment_row).transpose()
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
    fn account<'a>(
        &'a mut self,
        property_id: &'a str,
        account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query("SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=$1 AND id=$2 AND kind='guest_account' FOR UPDATE")
                .bind(property_id).bind(account_id).fetch_optional(&mut *self.connection).await?;
            row.as_ref().map(record_row).transpose()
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
            let changed = sqlx::query("UPDATE pms_records SET data_json=$1::jsonb,version=$2,updated_at=$3 WHERE id=$4 AND kind='guest_account' AND version=$5")
                .bind(data).bind(account.version).bind(account.updated_at).bind(&account.id).bind(account.version - 1)
                .execute(&mut *self.connection).await?.rows_affected();
            if changed != 1 {
                return Err(Error::from(conflict(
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
            sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,'entry',$3::jsonb,$4,$5) ON CONFLICT(id) DO NOTHING")
                .bind(&entry.id).bind(property_id).bind(data).bind(entry.version).bind(entry.updated_at)
                .execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn bump_property<'a>(
        &'a mut self,
        property_id: &'a str,
        version: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_properties SET version=$1,updated_at=$2 WHERE id=$3")
                .bind(version)
                .bind(now)
                .bind(property_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn mark_unallocated<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        amount: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET state='refund_review',entry_id=$1,received_at=$2,refund_state='requested',refund_amount_minor=$3,refund_reason='Payment received after the QR hold expired',refund_requested_by='system:stripe',updated_at=$4 WHERE id=$5")
                .bind(entry_id).bind(received_at).bind(amount).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn mark_succeeded<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET state='succeeded',entry_id=$1,received_at=$2,updated_at=$3 WHERE id=$4")
                .bind(entry_id).bind(received_at).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn mark_cancelled_requested<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_stripe_payments SET state='cancelled',updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn mark_cancelled<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET state='cancelled',updated_at=$1 WHERE id=$2 AND state IN ('requested','pending')").bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn pending_ids<'a>(
        &'a mut self,
        updated_before: i64,
        expires_after: i64,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT id FROM pms_stripe_payments WHERE state IN ('requested','pending') OR (state='cancelled' AND provider_id IS NOT NULL AND updated_at<$1 AND expires_at>$2) ORDER BY updated_at LIMIT 20")
                .bind(updated_before).bind(expires_after).fetch_all(&mut *self.connection).await?;
            rows.iter()
                .map(|row| row.try_get("id").map_err(Error::from))
                .collect()
        })
    }
    fn refund_queue_ids<'a>(&'a mut self) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT id FROM pms_stripe_payments WHERE refund_state IN ('approved','processing','requires_action') ORDER BY updated_at LIMIT 20")
                .fetch_all(&mut *self.connection).await?;
            rows.iter()
                .map(|row| row.try_get("id").map_err(Error::from))
                .collect()
        })
    }
    fn clear_error<'a>(&'a mut self, id: &'a str) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET last_error=NULL WHERE id=$1")
                .bind(id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn set_error<'a>(
        &'a mut self,
        id: &'a str,
        message: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET last_error=$1 WHERE id=$2")
                .bind(message)
                .bind(id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn remaining_receipt<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
        pocket: &'a str,
        entry_id: &'a str,
    ) -> PmsBoardFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=$1 AND kind='entry' AND data_json::jsonb->>'guestAccountId'=$2 LIMIT $3")
                .bind(property_id).bind(guest_account_id).bind(MAX_RECEIPT_ENTRIES as i64 + 1).fetch_all(&mut *self.connection).await?;
            if rows.len() > MAX_RECEIPT_ENTRIES {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "Guest receipt history exceeds this view.",
                )));
            }
            let mut entries: Vec<PmsRecord> =
                rows.iter().map(record_row).collect::<Result<_, _>>()?;
            entries.sort_by(|a, b| {
                int(&a.data, "at")
                    .cmp(&int(&b.data, "at"))
                    .then_with(|| a.id.cmp(&b.id))
            });
            let refund_ids: Vec<String> = entries
                .iter()
                .filter(|entry| {
                    text(&entry.data, "refundPocket").is_none()
                        && (text(&entry.data, "description") == Some("payment.refund_liability")
                            || (text(&entry.data, "kind") == Some("refund")
                                && text(&entry.data, "description")
                                    != Some("payment.refund_settle")))
                })
                .filter_map(|entry| text(&entry.data, "originalId").map(str::to_owned))
                .collect();
            let mut refund_pocket: HashMap<String, String> = HashMap::new();
            if !refund_ids.is_empty() {
                let refunds = sqlx::query("SELECT id,data_json FROM pms_records WHERE property_id=$1 AND kind='refund' AND id=ANY($2)")
                    .bind(property_id).bind(&refund_ids).fetch_all(&mut *self.connection).await?;
                for row in &refunds {
                    let raw: String = row.try_get("data_json")?;
                    let data: Value =
                        serde_json::from_str(&raw).map_err(|_| Error::from(record_invalid()))?;
                    if let Some(pocket) = text(&data, "pocket") {
                        let id: String = row.try_get("id")?;
                        refund_pocket.insert(id, pocket.to_owned());
                    }
                }
            }
            Ok(remaining_from(&entries, &refund_pocket, pocket, entry_id))
        })
    }
    fn request_refund_mark<'a>(
        &'a mut self,
        id: &'a str,
        amount: i64,
        reason: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET refund_generation=refund_generation+CASE WHEN refund_state='succeeded' THEN 1 ELSE 0 END,refund_id=NULL,refund_approved_by=NULL,refund_liability_posted=false,refund_state='requested',refund_reserved=true,refund_amount_minor=$1,refund_reason=$2,refund_requested_by=$3,updated_at=$4 WHERE id=$5")
                .bind(amount).bind(reason).bind(user_id).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn insert_refund_attempt<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("INSERT INTO pms_counter_refund_attempts(payment_id,generation,provider_id,amount_minor,reason,requested_by,approved_by,state,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,'processing',$8,$9) ON CONFLICT(payment_id,generation) DO NOTHING")
                .bind(&row.id).bind(row.refund_generation).bind(refund_id).bind(row.refund_amount_minor.unwrap_or(0))
                .bind(row.refund_reason.as_deref().unwrap_or("Counter refund"))
                .bind(row.refund_requested_by.as_deref().unwrap_or("system:stripe"))
                .bind(row.refund_approved_by.as_deref().unwrap_or("legacy:review"))
                .bind(now).bind(now).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn bind_refund<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET refund_id=$1,refund_state='processing',updated_at=$2 WHERE id=$3 AND refund_id IS NULL")
                .bind(refund_id).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn fail_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_counter_refund_attempts SET state='failed',updated_at=$1 WHERE payment_id=$2 AND generation=$3")
                .bind(now).bind(id).bind(generation).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn fail_refund<'a>(&'a mut self, id: &'a str, now: i64) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_stripe_payments SET refund_state='failed',updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn processing_refund<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET refund_state=$1,updated_at=$2 WHERE id=$3")
                .bind(state)
                .bind(now)
                .bind(id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }
    fn processing_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_counter_refund_attempts SET state=$1,updated_at=$2 WHERE payment_id=$3 AND generation=$4")
                .bind(state).bind(now).bind(id).bind(generation).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn succeed_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_counter_refund_attempts SET state='succeeded',updated_at=$1 WHERE payment_id=$2 AND generation=$3")
                .bind(now).bind(id).bind(generation).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn succeed_refund<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query(
                "UPDATE pms_stripe_payments SET refund_state='succeeded',updated_at=$1 WHERE id=$2",
            )
            .bind(now)
            .bind(id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
    fn recover_failed<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET refund_id=NULL,refund_generation=refund_generation+1,refund_state='approved',updated_at=$1 WHERE id=$2")
                .bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn recover_mark<'a>(
        &'a mut self,
        id: &'a str,
        payer_email: Option<&'a str>,
        note: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("UPDATE pms_stripe_payments SET payer_email=COALESCE($1,payer_email),last_error=$2,updated_at=$3 WHERE id=$4")
                .bind(payer_email).bind(note).bind(now).bind(id).execute(&mut *self.connection).await?;
            Ok(())
        })
    }
    fn finance_rows<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<CounterFinanceRow>, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE company_id=$1 AND refund_state IS NOT NULL ORDER BY updated_at DESC LIMIT 100")
                .bind(company_id).fetch_all(&mut *self.connection).await?;
            rows.iter()
                .map(|row| {
                    Ok(CounterFinanceRow {
                        id: row.try_get("id")?,
                        property_id: row.try_get("property_id")?,
                        guest_account_id: row.try_get("guest_account_id")?,
                        amount_minor: row.try_get("amount_minor")?,
                        refund_amount_minor: row.try_get("refund_amount_minor")?,
                        refund_state: row.try_get("refund_state")?,
                        last_error: row.try_get("last_error")?,
                        refund_reason: row.try_get("refund_reason")?,
                        payer_email: row.try_get("payer_email")?,
                    })
                })
                .collect()
        })
    }

    fn capture_request_money<'a>(
        &'a mut self,
        _company_id: &'a str,
        _key: &'a str,
        _amount_minor: i64,
        _business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        // Fail closed: the Finance producer port is composition-bound
        // (its wrapper overrides this on the same connection), so this
        // adapter never mints a money-snapshot row itself.
        Box::pin(async move { Err(Error::from(provider_unavailable())) })
    }
}

/// Finance money-capture port bound by composition on the repository's
/// own caller connection (TS `snapshotMoney(...).statement.run()` inside
/// the purchased transaction). The implementation locks the Finance
/// money-snapshot sources once and captures exactly one `requested`
/// THB snapshot on that connection; this owner mints no journal itself.
pub trait CounterRequestCapture: Send {
    fn capture_request_money<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        key: &'a str,
        amount_minor: i64,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError>;
}

/// Fail-closed capture until composition binds the Finance producer.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCounterRequestCapture;
impl CounterRequestCapture for UnavailableCounterRequestCapture {
    fn capture_request_money<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _key: &'a str,
        _amount_minor: i64,
        _business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(provider_unavailable()) })
    }
}

/// Settle-existing purchase guard for counter-Stripe creation (TS
/// `withPmsCounterPurchasedTransaction` capability checks). The actor
/// `pms.cashier` authority stays with the composition authorizer and the
/// domain actor gate; this guard carries only the Commercial
/// settle-existing entitlement, exactly like the sibling
/// `PgPmsStripeRefundPurchaseGuard`. No enforced PMS package document
/// exists yet, so the default preserves the retained disabled contract
/// (`enforced: false, settle_existing_allowed: true`); composition
/// replaces the facts through the Commercial capability-decision port
/// when enforced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PgPmsCounterPurchaseGuard {
    pub enforced: bool,
    pub settle_existing_allowed: bool,
}

impl Default for PgPmsCounterPurchaseGuard {
    fn default() -> Self {
        Self {
            enforced: false,
            settle_existing_allowed: true,
        }
    }
}

impl CounterPurchaseGuard for PgPmsCounterPurchaseGuard {
    fn require_purchase<'a>(
        &'a self,
        _company_id: &'a str,
        _property_id: Option<&'a str>,
        _permission: Option<&'a str>,
        _now: i64,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        let entitlement = PmsStayRoomEntitlement {
            enforced: self.enforced,
            settle_existing_allowed: self.settle_existing_allowed,
        };
        Box::pin(async move { entitlement.require_settle_existing() })
    }
}

/// Counter-payment repository that delegates every PMS row operation to
/// [`PgPmsCounterPaymentRepository`] and routes only the Finance
/// money-capture statement through the composition-bound
/// [`CounterRequestCapture`] port on the same caller connection, so the
/// insert and the capture commit or roll back together (the
/// `capture_money_quotes` precedent). Composition binds the port with
/// the Finance `requested`/THB producer; until then the unavailable
/// port fail-closes exactly like the unwrapped adapter.
pub struct PgPmsCounterCapturingRepository<'a, C: CounterRequestCapture> {
    inner: PgPmsCounterPaymentRepository<'a>,
    capture: C,
}

impl<'a, C: CounterRequestCapture> PgPmsCounterCapturingRepository<'a, C> {
    pub fn new(connection: &'a mut PgConnection, capture: C) -> Self {
        Self {
            inner: PgPmsCounterPaymentRepository::new(connection),
            capture,
        }
    }

    pub fn new_migration(connection: &'a mut PgConnection, capture: C) -> Self {
        Self {
            inner: PgPmsCounterPaymentRepository::new_migration(connection),
            capture,
        }
    }

    /// Caller-unit connection for a composition-bound effect port that
    /// must run on this same unit.
    pub fn connection_mut(&mut self) -> &mut PgConnection {
        self.inner.connection_mut()
    }
}

impl<C: CounterRequestCapture> CounterPaymentRepository for PgPmsCounterCapturingRepository<'_, C> {
    type Error = Error;

    fn by_key<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, String)>, Self::Error> {
        self.inner.by_key(key)
    }
    fn property<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPropertyFacts>, Self::Error> {
        self.inner.property(property_id)
    }
    fn guest_state<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner.guest_state(property_id, guest_account_id)
    }
    fn pos_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<(String, bool)>, Self::Error> {
        self.inner.pos_connection(company_id)
    }
    fn pos_clearing<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner.pos_clearing(company_id)
    }
    fn insert_payment<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_payment(row)
    }
    fn by_id<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        self.inner.by_id(id)
    }
    fn by_id_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        self.inner.by_id_company(id, company_id)
    }
    fn bind_qr<'a>(
        &'a mut self,
        id: &'a str,
        provider_id: &'a str,
        qr: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.bind_qr(id, provider_id, qr, now)
    }
    fn mark_received<'a>(
        &'a mut self,
        id: &'a str,
        at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_received(id, at)
    }
    fn mark_succeeded_at<'a>(
        &'a mut self,
        id: &'a str,
        at: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_succeeded_at(id, at)
    }
    fn property_of<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        self.inner.property_of(id, company_id)
    }
    fn locked<'a>(
        &'a mut self,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        self.inner.locked(id)
    }
    fn locked_company<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<CounterPaymentRow>, Self::Error> {
        self.inner.locked_company(id, company_id)
    }
    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.write_context()
    }
    fn account<'a>(
        &'a mut self,
        property_id: &'a str,
        account_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<PmsRecord>, Self::Error> {
        self.inner.account(property_id, account_id)
    }
    fn save_account<'a>(
        &'a mut self,
        account: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.save_account(account)
    }
    fn insert_entry<'a>(
        &'a mut self,
        property_id: &'a str,
        entry: &'a PmsRecord,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_entry(property_id, entry)
    }
    fn bump_property<'a>(
        &'a mut self,
        property_id: &'a str,
        version: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.bump_property(property_id, version, now)
    }
    fn mark_unallocated<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        amount: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .mark_unallocated(entry_id, received_at, amount, now, id)
    }
    fn mark_succeeded<'a>(
        &'a mut self,
        entry_id: &'a str,
        received_at: i64,
        now: i64,
        id: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_succeeded(entry_id, received_at, now, id)
    }
    fn mark_cancelled_requested<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_cancelled_requested(id, now)
    }
    fn mark_cancelled<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.mark_cancelled(id, now)
    }
    fn pending_ids<'a>(
        &'a mut self,
        updated_before: i64,
        expires_after: i64,
    ) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        self.inner.pending_ids(updated_before, expires_after)
    }
    fn refund_queue_ids<'a>(&'a mut self) -> PmsBoardFuture<'a, Vec<String>, Self::Error> {
        self.inner.refund_queue_ids()
    }
    fn clear_error<'a>(&'a mut self, id: &'a str) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.clear_error(id)
    }
    fn set_error<'a>(
        &'a mut self,
        id: &'a str,
        message: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.set_error(id, message)
    }
    fn remaining_receipt<'a>(
        &'a mut self,
        property_id: &'a str,
        guest_account_id: &'a str,
        pocket: &'a str,
        entry_id: &'a str,
    ) -> PmsBoardFuture<'a, i64, Self::Error> {
        self.inner
            .remaining_receipt(property_id, guest_account_id, pocket, entry_id)
    }
    fn request_refund_mark<'a>(
        &'a mut self,
        id: &'a str,
        amount: i64,
        reason: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner
            .request_refund_mark(id, amount, reason, user_id, now)
    }
    fn insert_refund_attempt<'a>(
        &'a mut self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.insert_refund_attempt(row, refund_id, now)
    }
    fn bind_refund<'a>(
        &'a mut self,
        id: &'a str,
        refund_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.bind_refund(id, refund_id, now)
    }
    fn fail_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.fail_attempt(id, generation, now)
    }
    fn fail_refund<'a>(&'a mut self, id: &'a str, now: i64) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.fail_refund(id, now)
    }
    fn processing_refund<'a>(
        &'a mut self,
        id: &'a str,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.processing_refund(id, state, now)
    }
    fn processing_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        state: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.processing_attempt(id, generation, state, now)
    }
    fn succeed_attempt<'a>(
        &'a mut self,
        id: &'a str,
        generation: i64,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.succeed_attempt(id, generation, now)
    }
    fn succeed_refund<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.succeed_refund(id, now)
    }
    fn recover_failed<'a>(
        &'a mut self,
        id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.recover_failed(id, now)
    }
    fn recover_mark<'a>(
        &'a mut self,
        id: &'a str,
        payer_email: Option<&'a str>,
        note: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        self.inner.recover_mark(id, payer_email, note, now)
    }
    fn finance_rows<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<CounterFinanceRow>, Self::Error> {
        self.inner.finance_rows(company_id)
    }
    fn capture_request_money<'a>(
        &'a mut self,
        company_id: &'a str,
        key: &'a str,
        amount_minor: i64,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.capture
                .capture_request_money(
                    self.inner.connection_mut(),
                    company_id,
                    key,
                    amount_minor,
                    business_date,
                )
                .await
                .map_err(Error::from)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn counter_purchase_guard_preserves_disabled_contract() {
        let guard = PgPmsCounterPurchaseGuard::default();
        guard
            .require_purchase("company", Some("prop"), Some("pms.cashier"), 1)
            .await
            .unwrap();
        let denied = PgPmsCounterPurchaseGuard {
            enforced: true,
            settle_existing_allowed: false,
        };
        let error = denied
            .require_purchase("company", None, None, 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }
}
