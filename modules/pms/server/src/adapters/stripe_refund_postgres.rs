//! PostgreSQL adapter for the native PMS counter-Stripe refund approval.
//!
//! Only PMS-owned rows are read or written: `pms_stripe_payments`,
//! `pms_properties` and `pms_records`. The caller owns the transaction; this
//! adapter never commits, retries, calls a provider or mints authority.
//! Reads reuse the retained native lock/read plans
//! (`pms_rd_stripe_payment_property`, `pms_lock_stripe_payment_by_company`,
//! `pms_rd_write_context`) and the approved mark is the retained `pms_w062`
//! update. `remaining_receipt` replicates TS `availableReceiptSources(...,
//! false)` over the guest account's entry records; the snapshot
//! receipt-allocation-credit release is Finance-owned
//! (`finance_rd_pms_receipt_credits` hydrate, cf. `application::booking`)
//! and stays composition-bound — omitting it only understates the remaining
//! amount, so approval fails closed with `PMS_REFUND_EXCEEDS_BALANCE`.
use crate::application::refund::PmsRefundProperty;
use crate::application::room_board::PmsBoardFuture;
use crate::application::stripe_refund::{
    PmsRefundAllocationFacts, PmsStripeRefundPurchaseGuard, PmsStripeRefundRepository,
};
use crate::domain::refund::{conflict, record_invalid_for_adapter, unavailable};
use crate::domain::room_board::PmsRecord;
use crate::domain::stay_room::PmsStayRoomEntitlement;
use crate::domain::stripe_refund::StripeRefundPaymentRow;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::HashMap;

type Error = PgTransactionError<BusinessError>;

const PAYMENT_COLUMNS: &str = "id,company_id,property_id,guest_account_id,state,kind,entry_id,\
    refund_state,refund_amount_minor,refund_requested_by,refund_reserved,refund_liability_posted";
const MAX_RECEIPT_ENTRIES: usize = 10_000;

fn record_invalid() -> BusinessError {
    record_invalid_for_adapter()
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

fn payment_row(row: &PgRow) -> Result<StripeRefundPaymentRow, Error> {
    Ok(StripeRefundPaymentRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        property_id: row.try_get("property_id")?,
        guest_account_id: row.try_get("guest_account_id")?,
        state: row.try_get("state")?,
        kind: row.try_get("kind")?,
        entry_id: row.try_get("entry_id")?,
        refund_state: row.try_get("refund_state")?,
        refund_amount_minor: row.try_get("refund_amount_minor")?,
        refund_requested_by: row.try_get("refund_requested_by")?,
        refund_reserved: row.try_get("refund_reserved")?,
        refund_liability_posted: row.try_get("refund_liability_posted")?,
    })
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

/// TS `availableReceiptSources(s, guest, pocket, false)` without the
/// allocation-credit release (see module doc); holds are not excluded.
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

/// PMS-owned counter-Stripe refund repository bound to one caller-owned
/// connection.
pub struct PgPmsStripeRefundRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPmsStripeRefundRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

/// Settle-existing purchase guard for counter-Stripe refund approval (TS
/// `tx.authorize(actor, 'pms.approve')` plus the transaction purchase at
/// `application/pms-stripe.ts:499,518`). The actor `pms.approve` check stays
/// in the service (`require_approval_permission`); this guard carries only
/// the Commercial settle-existing entitlement, exactly like the sibling
/// booking-refund guard in composition. No enforced PMS package document
/// exists yet, so the default preserves the retained disabled contract
/// (`enforced: false, settle_existing_allowed: true`); composition replaces
/// the facts through the Commercial capability-decision port when enforced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PgPmsStripeRefundPurchaseGuard {
    pub enforced: bool,
    pub settle_existing_allowed: bool,
}

impl Default for PgPmsStripeRefundPurchaseGuard {
    fn default() -> Self {
        Self {
            enforced: false,
            settle_existing_allowed: true,
        }
    }
}

impl PmsStripeRefundPurchaseGuard for PgPmsStripeRefundPurchaseGuard {
    fn require_approve<'a>(
        &'a self,
        _property_id: &'a str,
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

impl PmsStripeRefundRepository for PgPmsStripeRefundRepository<'_> {
    type Error = Error;

    fn approval_property<'a>(
        &'a mut self,
        payment_id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT property_id FROM pms_stripe_payments WHERE id=$1 AND company_id=$2",
            )
            .bind(payment_id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref()
                .map(|row| row.try_get("property_id").map_err(Error::from))
                .transpose()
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

    fn write_context<'a>(&'a mut self) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            sqlx::query("SELECT set_config('erpx.pms_write','on',true)")
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn locked_payment<'a>(
        &'a mut self,
        payment_id: &'a str,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Option<StripeRefundPaymentRow>, Self::Error> {
        Box::pin(async move {
            let sql = format!(
                "SELECT {PAYMENT_COLUMNS} FROM pms_stripe_payments \
                 WHERE id=$1 AND company_id=$2 FOR UPDATE"
            );
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(payment_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.as_ref().map(payment_row).transpose()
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
            let rows = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND kind='entry' \
                   AND data_json::jsonb->>'guestAccountId'=$2 LIMIT $3",
            )
            .bind(property_id)
            .bind(guest_account_id)
            .bind(MAX_RECEIPT_ENTRIES as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > MAX_RECEIPT_ENTRIES {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "Guest receipt history exceeds this view.",
                )));
            }
            let mut entries: Vec<PmsRecord> =
                rows.iter().map(record_row).collect::<Result<_, _>>()?;
            // TS sorts by `data.at`, then id, before budgets are built.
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
                let refunds = sqlx::query(
                    "SELECT id,data_json FROM pms_records \
                     WHERE property_id=$1 AND kind='refund' AND id=ANY($2)",
                )
                .bind(property_id)
                .bind(&refund_ids)
                .fetch_all(&mut *self.connection)
                .await?;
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
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
                 VALUES($1,$2,'entry',$3::jsonb,$4,$5) ON CONFLICT(id) DO NOTHING",
            )
            .bind(&entry.id)
            .bind(property_id)
            .bind(data)
            .bind(entry.version)
            .bind(entry.updated_at)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn allocation_facts<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsRefundAllocationFacts, Self::Error> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT id,kind,data_json,version,updated_at FROM pms_records \
                 WHERE property_id=$1 AND kind IN ('guest_account','entry','refund') \
                 ORDER BY id LIMIT $2",
            )
            .bind(property_id)
            .bind(MAX_RECEIPT_ENTRIES as i64 + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if rows.len() > MAX_RECEIPT_ENTRIES {
                return Err(Error::from(unavailable(
                    "PMS_REFUND_READ_LIMIT",
                    "Guest allocation history exceeds this view.",
                )));
            }
            let records: Vec<PmsRecord> = rows.iter().map(record_row).collect::<Result<_, _>>()?;
            Ok(PmsRefundAllocationFacts::from_records(&records))
        })
    }

    fn mark_approved<'a>(
        &'a mut self,
        payment_id: &'a str,
        approver_user_id: &'a str,
        now: i64,
    ) -> PmsBoardFuture<'a, (), Self::Error> {
        Box::pin(async move {
            // Retained `pms_w062` (pms_owner_write.rs:300).
            sqlx::query(
                "UPDATE pms_stripe_payments SET refund_state='approved',refund_reserved=false,\
                    refund_liability_posted=true,refund_approved_by=$1,updated_at=$2 WHERE id=$3",
            )
            .bind(approver_user_id)
            .bind(now)
            .bind(payment_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod pure_tests {
    use super::*;
    use serde_json::json;

    fn entry(id: &str, at: i64, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.into(),
            kind: "entry".into(),
            version: 1,
            updated_at: at,
            data,
        }
    }

    #[test]
    fn remaining_subtracts_allocations_and_liabilities_without_holds() {
        let entries = vec![
            entry(
                "entry-1",
                1,
                json!({"kind":"payment","reference":"pi-1","total":5000,"at":1,"guestAccountId":"guest-1"}),
            ),
            entry(
                "entry-2",
                2,
                json!({"kind":"allocation","description":"Allocate advance payment","total":2000,"at":2,"guestAccountId":"guest-1","funding":[{"entryId":"entry-1","amount":2000}]}),
            ),
            entry(
                "entry-3",
                3,
                json!({"kind":"allocation","description":"payment.refund_liability","refundPocket":"advance","total":1000,"at":3,"guestAccountId":"guest-1","funding":[{"entryId":"entry-1","amount":1000}]}),
            ),
        ];
        assert_eq!(
            remaining_from(&entries, &HashMap::new(), "advance", "entry-1"),
            2000
        );
        assert_eq!(
            remaining_from(&entries, &HashMap::new(), "deposit", "entry-1"),
            0
        );
        assert_eq!(
            remaining_from(&entries, &HashMap::new(), "advance", "missing"),
            0
        );
    }

    #[test]
    fn remaining_uses_refund_record_pocket_and_fifo_allocation() {
        let mut pockets = HashMap::new();
        pockets.insert("refund-1".to_owned(), "deposit".to_owned());
        let entries = vec![
            entry("dep-1", 1, json!({"kind":"deposit","total":3000,"at":1})),
            entry(
                "entry-9",
                2,
                json!({"kind":"refund","description":"payment.refund","originalId":"refund-1","at":2,"funding":[{"entryId":"dep-1","amount":500}]}),
            ),
            entry(
                "pay-1",
                3,
                json!({"kind":"payment","reference":"pi-2","total":5000,"at":3}),
            ),
            entry(
                "pay-2",
                4,
                json!({"kind":"payment","reference":"pi-3","total":5000,"at":4}),
            ),
            entry(
                "alloc",
                5,
                json!({"kind":"allocation","description":"Allocate advance payment","total":7000,"at":5}),
            ),
        ];
        assert_eq!(remaining_from(&entries, &pockets, "deposit", "dep-1"), 2500);
        assert_eq!(remaining_from(&entries, &pockets, "advance", "pay-1"), 0);
        assert_eq!(remaining_from(&entries, &pockets, "advance", "pay-2"), 3000);
    }

    #[tokio::test]
    async fn purchase_guard_preserves_disabled_contract_until_enforced() {
        let guard = PgPmsStripeRefundPurchaseGuard::default();
        guard
            .require_approve("prop-1", Some("pms.approve"), 1)
            .await
            .unwrap();

        let allowed = PgPmsStripeRefundPurchaseGuard {
            enforced: true,
            settle_existing_allowed: true,
        };
        allowed
            .require_approve("prop-1", Some("pms.approve"), 1)
            .await
            .unwrap();

        let denied = PgPmsStripeRefundPurchaseGuard {
            enforced: true,
            settle_existing_allowed: false,
        };
        let error = denied
            .require_approve("prop-1", Some("pms.approve"), 1)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::application::stripe_refund::PmsStripeRefundRepository;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;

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
             VALUES('guest-1','prop-1','guest_account','{\"state\":\"open\",\"advance\":5000}',1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (id, at, data) in [
            (
                "entry-1",
                1,
                r#"{"guestAccountId":"guest-1","kind":"payment","reference":"pi-1","total":5000,"at":1}"#,
            ),
            (
                "entry-2",
                2,
                r#"{"guestAccountId":"guest-1","kind":"allocation","description":"Allocate advance payment","total":2000,"at":2,"funding":[{"entryId":"entry-1","amount":2000}]}"#,
            ),
            (
                "entry-3",
                3,
                r#"{"guestAccountId":"guest-1","kind":"allocation","description":"payment.refund_liability","refundPocket":"advance","total":1000,"at":3,"funding":[{"entryId":"entry-1","amount":1000}]}"#,
            ),
        ] {
            sqlx::query(
                "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
                 VALUES($1,'prop-1','entry',$2::jsonb,1,$3)",
            )
            .bind(id)
            .bind(data)
            .bind(at)
            .execute(pool.raw())
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO pms_stripe_payments(id,request_hash,property_id,guest_account_id,company_id,account_id,livemode,kind,amount_minor,state,entry_id,expires_at,created_by,created_at,updated_at,refund_state,refund_amount_minor,refund_requested_by,refund_reserved,refund_liability_posted) \
             VALUES('payment-1','hash','prop-1','guest-1','co-1','acct-1',false,'receipt',5000,'succeeded','entry-1',9999,'maker',1,1,'requested',1000,'cashier',true,false)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn stripe_refund_repository_round_trip() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping stripe_refund_repository_round_trip: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        fixture::with_database(2, |pool| async move {
            seed(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut repository = PgPmsStripeRefundRepository::new(&mut connection);

            assert_eq!(
                repository.approval_property("payment-1", "co-1").await.unwrap(),
                Some("prop-1".to_owned())
            );
            assert_eq!(
                repository.approval_property("payment-1", "other-co").await.unwrap(),
                None
            );
            let property = repository.property("prop-1").await.unwrap().unwrap();
            assert_eq!(property.company_id, "co-1");

            let row = repository.locked_payment("payment-1", "co-1").await.unwrap().unwrap();
            assert_eq!(row.guest_account_id, "guest-1");
            assert_eq!(row.refund_state.as_deref(), Some("requested"));
            assert_eq!(row.refund_amount_minor, Some(1000));
            assert!(row.refund_reserved && !row.refund_liability_posted);

            assert_eq!(
                repository.remaining_receipt("prop-1", "guest-1", "advance", "entry-1").await.unwrap(),
                2000
            );
            assert_eq!(
                repository.remaining_receipt("prop-1", "guest-1", "deposit", "entry-1").await.unwrap(),
                0
            );

            let mut account = repository.account("prop-1", "guest-1").await.unwrap().unwrap();
            account.version += 1;
            account.updated_at = 7;
            account.data["advance"] = json!(4000);
            repository.save_account(&account).await.unwrap();
            let entry = PmsRecord {
                id: "entry-liability".into(),
                kind: "entry".into(),
                version: 1,
                updated_at: 7,
                data: json!({"guestAccountId":"guest-1","description":"payment.refund_liability"}),
            };
            repository.insert_entry("prop-1", &entry).await.unwrap();
            // A replayed liability insert keeps the first retained entry.
            repository.insert_entry("prop-1", &entry).await.unwrap();

            repository.mark_approved("payment-1", "manager-1", 42).await.unwrap();
            drop(repository);
            let marked = sqlx::query(
                "SELECT refund_state,refund_approved_by,refund_reserved,refund_liability_posted,updated_at \
                 FROM pms_stripe_payments WHERE id='payment-1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(marked.try_get::<String, _>("refund_state").unwrap(), "approved");
            assert_eq!(marked.try_get::<String, _>("refund_approved_by").unwrap(), "manager-1");
            assert!(!marked.try_get::<bool, _>("refund_reserved").unwrap());
            assert!(marked.try_get::<bool, _>("refund_liability_posted").unwrap());
            assert_eq!(marked.try_get::<i64, _>("updated_at").unwrap(), 42);
        })
        .await;
    }
}
