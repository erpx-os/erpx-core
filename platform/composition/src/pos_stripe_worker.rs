//! Native Stripe `complete_sale` drain worker.
//!
//! One bounded cycle per exact Holding database. The worker claims only
//! `complete_sale` jobs from the retained `pos_jobs` queue, runs the native
//! POS `SaleComplete` command through the same owner ports the HTTP route uses,
//! and commits the exact queued Finance/Inventory effects on the same
//! serializable Holding unit. The retained TypeScript `drainPos` must invoke
//! this worker and fails closed without it; there is no TS completion fallback.
use crate::pos_effects::{PosEffectFlush, flush_pos_effects};
use erpx_finance_server::public::FinanceActor;
use erpx_finance_server::public::pos_sources::{
    PosBankTransaction as PosBankSnapshot, read_open_period_for_date,
};
use erpx_inventory_server::public::availability_read::read_availability;
use erpx_inventory_server::public::pos_consumption::{
    PosConsumptionPart as InventoryConsumptionPart, require_pos_consumption_date,
};
use erpx_organization_server::public::pos_issuer::read_company_display_name;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pos_server::public::commands::{
    PgPosCommandRepository, PosActor, PosBankTransaction as PosDomainBankTransaction, PosCommand,
    PosCommandRepository, PosConsumptionPart, PosFinancePort, PosFuture,
    PosHospitalityPort, PosInventoryPort, PosInvoiceAllocationRequest, PosInvoiceRequest,
    PosJournalRequest, PosOrganizationPort, PosReceiptRequest,
    PosRefundPaymentRequest, PosResult, PosReturnPart, PosSaleMoneyRequest, PosStockRow,
    execute_pos_command,
};
use serde::Deserialize;
use sqlx::Acquire;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const DRAIN_LOCK: i64 = 905_317_441;
const MAX_CYCLE: usize = 8;
const MAX_ATTEMPTS: i64 = 8;
const RETRY_BASE_MS: i64 = 30_000;
const MAX_JOB_AGE_MS: i64 = 23 * 60 * 60 * 1000;

fn retry_at(attempts: i64, now_ms: i64) -> i64 {
    now_ms.saturating_add(RETRY_BASE_MS.saturating_mul(1i64 << attempts.clamp(0, 6)))
}

fn retry_state(attempts: i64, code: &str, created_at: i64, now_ms: i64) -> &'static str {
    let terminal = attempts >= MAX_ATTEMPTS
        || matches!(
            code,
            "QUEUED_AUTHORITY_CHANGED"
                | "PERMISSION_REQUIRED"
                | "WORK_CONTEXT_CHANGED"
                | "POS_PROVIDER_LOOKUP_REQUIRED"
                | "POS_STRIPE_REQUEST_INVALID"
                | "POS_STRIPE_EVIDENCE_MISMATCH"
        )
        || now_ms.saturating_sub(created_at) >= MAX_JOB_AGE_MS;
    if terminal {
        "exception"
    } else {
        "pending"
    }
}

const SALE_UNPAID: &str = "POS_STRIPE_SALE_UNPAID";

fn unpaid_retry_state(attempts: i64, created_at: i64, now_ms: i64) -> &'static str {
    retry_state(attempts, SALE_UNPAID, created_at, now_ms)
}

fn command_code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "POS_STRIPE_COMMAND_FAILED",
    }
}

#[derive(Deserialize)]
struct DatabaseManifest {
    version: u8,
    databases: BTreeMap<String, String>,
    slots: Vec<DatabaseManifestSlot>,
}

#[derive(Deserialize)]
struct DatabaseManifestSlot {
    id: String,
    write: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, &'static str> {
    let slot = manifest
        .slots
        .iter()
        .find(|slot| slot.id == holding)
        .ok_or("POS_STRIPE_HOLDING_NOT_FOUND")?;
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("POS_STRIPE_DATABASE_NOT_CONFIGURED")
}

async fn open(url: &str) -> Result<DatabasePool, &'static str> {
    let config = DatabaseConfig::from_url(url).map_err(|_| "POS_STRIPE_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 2,
            acquire_timeout: std::time::Duration::from_secs(10),
        },
    )
    .await
    .map_err(|_| "POS_STRIPE_DATABASE_UNAVAILABLE")
}

struct FixedClock(TimestampMillis);
impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

struct DrainFinance {
    business_date: String,
    period_open: bool,
    party_exists: bool,
    journals: Vec<PosJournalRequest>,
    receipts: Vec<PosReceiptRequest>,
    invoices: Vec<PosInvoiceRequest>,
    refund_payments: Vec<PosRefundPaymentRequest>,
    sale_money: Vec<PosSaleMoneyRequest>,
    invoice_allocations: Vec<PosInvoiceAllocationRequest>,
    bank: Option<PosBankSnapshot>,
    bank_matches: Vec<(String, String)>,
}

#[derive(Default)]
struct DrainInventory {
    dates: Vec<(CompanyId, Vec<PosConsumptionPart>, String)>,
    parts: Vec<PosConsumptionPart>,
    returns: Vec<PosReturnPart>,
}

impl PosInventoryPort for DrainInventory {
    fn require_consumption_date<'a>(
        &'a mut self,
        company: &'a CompanyId,
        parts: &'a [PosConsumptionPart],
        date: &'a str,
    ) -> PosFuture<'a, ()> {
        self.dates
            .push((company.clone(), parts.to_vec(), date.to_owned()));
        Box::pin(async { Ok(()) })
    }

    fn queue_consumption<'a>(&'a mut self, parts: &'a [PosConsumptionPart]) -> PosFuture<'a, i64> {
        Box::pin(async move {
            self.parts.extend_from_slice(parts);
            Ok(parts.iter().map(|p| p.expected_value_minor).sum())
        })
    }
    fn queue_return<'a>(&'a mut self, parts: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.returns.extend_from_slice(parts);
            Ok(())
        })
    }
}

impl PosFinancePort for DrainFinance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, date: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async move {
            if date == self.business_date && self.period_open {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_PERIOD_CLOSED",
                    "Open the Finance period for this business date.",
                ))
            }
        })
    }
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async move {
            let journal_id = format!("journal-{}", request.source_key);
            self.journals.push(request.clone());
            Ok(Some(journal_id))
        })
    }
    fn party_exists<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(self.party_exists) })
    }
    fn record_receipt<'a>(&'a mut self, request: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.receipts.push(request.clone());
            Ok(())
        })
    }
    fn record_invoice<'a>(&'a mut self, request: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.invoices.push(request.clone());
            Ok(())
        })
    }
    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosDomainBankTransaction>> {
        Box::pin(async move {
            Ok(self
                .bank
                .as_ref()
                .filter(|b| b.id == id)
                .map(|b| PosDomainBankTransaction {
                    id: b.id.clone(),
                    version: b.version,
                    match_status: b.match_status.clone(),
                    bank_account: b.bank_account.clone(),
                    currency: b.currency.clone(),
                    amount_minor: b.amount_minor,
                    external_id: b.external_id.clone(),
                    transaction_date: b.transaction_date.clone(),
                }))
        })
    }
    fn attach_bank_payment<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        finance_payment_id: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.bank_matches.push((
                bank_transaction_id.to_owned(),
                finance_payment_id.to_owned(),
            ));
            Ok(())
        })
    }
    fn record_refund_payment<'a>(
        &'a mut self,
        request: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.refund_payments.push(request.clone());
            Ok(())
        })
    }
    fn capture_sale_money<'a>(&'a mut self, request: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.sale_money.push(request.clone());
            Ok(())
        })
    }
    fn allocate_invoice<'a>(
        &'a mut self,
        request: &'a PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.invoice_allocations.push(request.clone());
            Ok(())
        })
    }
}

struct DrainHospitality;
impl PosHospitalityPort for DrainHospitality {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(true) })
    }
    fn room_charge_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
}

struct DrainOrganization(String);
impl PosOrganizationPort for DrainOrganization {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async move { Ok(self.0.clone()) })
    }
}

struct ClaimedJob {
    id: String,
    company_id: String,
    record_id: String,
    payload: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CompletionPayload {
    accounting_date: Option<String>,
}

async fn process_one(
    connection: &mut sqlx::PgConnection,
    holding: &str,
    job: ClaimedJob,
    token: &str,
    now_ms: i64,
) -> Result<bool, &'static str> {
    let company = CompanyId::new(&job.company_id).map_err(|_| "POS_STRIPE_COMPANY_INVALID")?;
    let holding_id = HoldingId::new(holding).map_err(|_| "POS_STRIPE_HOLDING_INVALID")?;
    let actor = PosActor::system(holding_id, company.clone());
    let mut repository = PgPosCommandRepository::new(connection);
    let sale = repository
        .sale(&company, &job.record_id)
        .await
        .map_err(|_| "POS_STRIPE_SALE_UNAVAILABLE")?
        .ok_or("POS_STRIPE_SALE_MISSING")?;
    if sale.state == "completed" {
        return Ok(false);
    }
    let paid = repository
        .sale_paid_total(&sale.id)
        .await
        .map_err(|_| "POS_STRIPE_PAYMENT_TOTAL_UNAVAILABLE")?;
    if paid != sale.total_minor {
        return Ok(true);
    }
    let payload: CompletionPayload =
        serde_json::from_str(job.payload.as_deref().unwrap_or("{}"))
            .map_err(|_| "POS_STRIPE_COMPLETION_PAYLOAD_INVALID")?;
    let key = CommandKey::new(format!("pos-stripe:{}:{}", job.id, sale.id))
        .map_err(|_| "POS_STRIPE_COMMAND_KEY_INVALID")?;
    let command = PosCommand::for_stripe_sale_completion(
        key,
        &sale.id,
        sale.version,
        payload.accounting_date.as_deref(),
    )
    .map_err(|_| "POS_STRIPE_COMMAND_INVALID")?;
    let business_date = payload.accounting_date.unwrap_or(sale.business_date);
    drop(repository);
    let period_open = read_open_period_for_date(connection, company.as_str(), &business_date)
        .await
        .map_err(|_| "POS_STRIPE_PERIOD_UNAVAILABLE")?
        .is_some();
    let issuer = read_company_display_name(connection, company.as_str())
        .await
        .map_err(|_| "POS_STRIPE_ISSUER_UNAVAILABLE")?;
    let stock_rows = read_availability(connection, company.as_str(), None)
        .await
        .map_err(|_| "POS_STRIPE_STOCK_UNAVAILABLE")?;
    let stock: Vec<PosStockRow> = stock_rows
        .into_iter()
        .map(|row| {
            Ok::<_, &'static str>(PosStockRow {
                warehouse_id: row.warehouse_id,
                product_id: row.product_id,
                quantity_milli: row.quantity_milli,
                reserved_milli: row
                    .reserved_milli
                    .checked_add(row.quarantined_milli)
                    .ok_or("POS_STRIPE_STOCK_UNAVAILABLE")?,
                value_minor: row.value_minor,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let hotel = PgPosCommandRepository::new(connection)
        .company_hotel_registers(&company)
        .await
        .map_err(|_| "POS_STRIPE_HOSPITALITY_UNAVAILABLE")?;
    if hotel {
        return Err("POS_STRIPE_HOSPITALITY_PORT_REQUIRED");
    }
    let party_exists = match sale.party_id.as_deref() {
        Some(party) => erpx_finance_server::public::pos_sources::finance_party_exists(
            connection,
            company.as_str(),
            party,
        )
        .await
        .map_err(|_| "POS_STRIPE_FINANCE_SOURCE_UNAVAILABLE")?,
        None => false,
    };
    let mut repository = PgPosCommandRepository::new(connection);
    let mut finance = DrainFinance {
        business_date,
        period_open,
        party_exists,
        journals: Vec::new(),
        receipts: Vec::new(),
        invoices: Vec::new(),
        refund_payments: Vec::new(),
        sale_money: Vec::new(),
        invoice_allocations: Vec::new(),
        bank: None,
        bank_matches: Vec::new(),
    };
    let mut inventory = DrainInventory::default();
    let mut hospitality = DrainHospitality;
    let mut organization = DrainOrganization(issuer);
    let result: PosResult = execute_pos_command(
        &actor,
        &command,
        &mut repository,
        None,
        Some(&stock),
        &mut finance,
        &mut inventory,
        &mut hospitality,
        &mut organization,
        TimestampMillis::new(now_ms),
    )
    .await
    .map_err(command_code)?;
    let sale_documents = repository.take_sale_documents();
    drop(repository);
    for (company, parts, date) in &inventory.dates {
        let parts: Vec<_> = parts
            .iter()
            .map(|part| InventoryConsumptionPart {
                fulfillment_id: part.fulfillment_id.clone(),
                warehouse_id: part.warehouse_id.clone(),
                product_id: part.product_id.clone(),
                quantity_milli: part.quantity_milli,
                expected_value_minor: part.expected_value_minor,
            })
            .collect();
        require_pos_consumption_date(connection, company.as_str(), &parts, date)
            .await
            .map_err(|_| "POS_STRIPE_INVENTORY_DATE_INVALID")?;
    }
    // The native command decided the exact owner effects on this unit. Write
    // them with the owning Rust owners before the job is marked complete.
    let finance_actor = FinanceActor {
        user_id: actor.user_id.clone(),
        holding_id: actor.holding_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
    };
    flush_pos_effects(
        connection,
        &FixedClock(TimestampMillis::new(now_ms)),
        &finance_actor,
        PosEffectFlush {
            journals: &finance.journals,
            receipts: &finance.receipts,
            invoices: &finance.invoices,
            sale_documents: &sale_documents,
            refund_payments: &finance.refund_payments,
            sale_money: &finance.sale_money,
            invoice_allocations: &finance.invoice_allocations,
            bank_matches: &finance.bank_matches,
            consumption: &inventory.parts,
            returns: &inventory.returns,
        },
    )
    .await
    .map_err(|error| {
        eprintln!("POS_STRIPE_FLUSH_ERROR: {error:?}");
        "POS_STRIPE_EFFECTS_FAILED"
    })?;
    let _ = result;
    let _ = token;
    Ok(false)
}

/// CLI entry: `pos-stripe-worker --once --database-manifest <path> --holding <id>`.
pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document = std::fs::read_to_string(path).map_err(|_| "POS_STRIPE_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "POS_STRIPE_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("POS_STRIPE_MANIFEST_VERSION");
    }
    let url = holding_url(&manifest, holding)?;
    let pool = open(url).await?;
    let result = run_once(&pool, holding).await;
    pool.close().await;
    result
}

async fn run_once(pool: &DatabasePool, holding: &str) -> Result<String, &'static str> {
    run_once_at(pool, holding, TimestampMillis::new(now())).await
}
pub(crate) async fn run_once_at(
    pool: &DatabasePool,
    holding: &str,
    at: TimestampMillis,
) -> Result<String, &'static str> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| "POS_STRIPE_DATABASE_UNAVAILABLE")?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(DRAIN_LOCK)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| "POS_STRIPE_LOCK_UNAVAILABLE")?;
    if !locked {
        return Ok(serde_json::json!({"holdings": [{"holdingId": holding, "applied": 0, "reason": "catalog-lock"}]}).to_string());
    }
    let result = drain(&mut connection, holding, at).await;
    let unlocked = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
        .bind(DRAIN_LOCK)
        .fetch_one(&mut *connection)
        .await;
    if !matches!(unlocked, Ok(true)) {
        connection.close_on_drop();
    }
    let (applied, errors) = result?;
    if !matches!(unlocked, Ok(true)) {
        return Err("POS_STRIPE_UNLOCK_FAILED");
    }
    Ok(serde_json::json!({
        "holdings": [{"holdingId": holding, "applied": applied, "errors": errors}]
    })
    .to_string())
}

async fn drain(
    connection: &mut sqlx::PgConnection,
    holding: &str,
    at: TimestampMillis,
) -> Result<(usize, Vec<String>), &'static str> {
    let mut applied = 0usize;
    let mut errors: Vec<String> = Vec::new();
    for _ in 0..MAX_CYCLE {
        let mut tx = connection
            .begin()
            .await
            .map_err(|_| "POS_STRIPE_TRANSACTION_UNAVAILABLE")?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .map_err(|_| "POS_STRIPE_TRANSACTION_ISOLATION_FAILED")?;
        let token: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| "POS_STRIPE_JOB_CLAIM_FAILED")?;
        let now_ms = at.get();
        let claimed: Option<(String, String, String, Option<String>, i64, i64)> = sqlx::query_as(
            "UPDATE pos_jobs SET state='running',lease_token=$1,lease_until=$2,attempts=attempts+1 \
             WHERE id=(SELECT id FROM pos_jobs WHERE kind='complete_sale' \
             AND (state='pending' OR (state='running' AND lease_until<$3)) \
             AND next_attempt_at<=$4 ORDER BY created_at FOR UPDATE SKIP LOCKED LIMIT 1) \
             RETURNING id, company_id, record_id, payload_json::text AS payload, attempts, created_at",
        )
        .bind(&token)
        .bind(now_ms + 120_000)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| "POS_STRIPE_JOB_CLAIM_FAILED")?;
        let Some((id, company_id, record_id, payload, attempts, created_at)) = claimed else {
            tx.commit()
                .await
                .map_err(|_| "POS_STRIPE_TRANSACTION_FAILED")?;
            break;
        };
        let job = ClaimedJob {
            id,
            company_id,
            record_id,
            payload,
        };
        let job_id = job.id.clone();
        sqlx::query("SAVEPOINT pos_stripe_effects")
            .execute(&mut *tx)
            .await
            .map_err(|_| "POS_STRIPE_TRANSACTION_FAILED")?;
        match process_one(&mut tx, holding, job, &token, now_ms).await {
            Ok(retry) => {
                let state = if retry {
                    unpaid_retry_state(attempts, created_at, now_ms)
                } else {
                    "completed"
                };
                let (next_attempts, last_error) = if state == "exception" {
                    (attempts, Some(SALE_UNPAID))
                } else {
                    (0, None)
                };
                sqlx::query(
                    "UPDATE pos_jobs SET state=$1,next_attempt_at=$2,attempts=$3,lease_until=NULL, \
                     lease_token=NULL,last_error=$4 WHERE id=$5 AND lease_token=$6",
                )
                .bind(state)
                .bind(now_ms + 15_000)
                .bind(next_attempts)
                .bind(last_error)
                .bind(&job_id)
                .bind(&token)
                .execute(&mut *tx)
                .await
                .map_err(|_| "POS_STRIPE_JOB_COMPLETE_FAILED")?;
                tx.commit()
                    .await
                    .map_err(|_| "POS_STRIPE_TRANSACTION_FAILED")?;
                applied += 1;
            }
            Err(code) => {
                sqlx::query("ROLLBACK TO SAVEPOINT pos_stripe_effects")
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| "POS_STRIPE_TRANSACTION_FAILED")?;
                sqlx::query(
                    "UPDATE pos_jobs SET state=$1,next_attempt_at=$2,last_error=$3, \
                     lease_until=NULL,lease_token=NULL WHERE id=$4 AND lease_token=$5",
                )
                .bind(retry_state(attempts, code, created_at, now_ms))
                .bind(retry_at(attempts, now_ms))
                .bind(code)
                .bind(&job_id)
                .bind(&token)
                .execute(&mut *tx)
                .await
                .map_err(|_| "POS_STRIPE_JOB_RETRY_FAILED")?;
                tx.commit()
                    .await
                    .map_err(|_| "POS_STRIPE_TRANSACTION_FAILED")?;
                errors.push(format!("{job_id}:{code}"));
                break;
            }
        }
    }
    Ok((applied, errors))
}

#[cfg(test)]
mod tests {
    use super::{command_code, retry_at, retry_state, unpaid_retry_state};
    use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};

    #[test]
    fn retry_stays_pending_below_attempt_limit() {
        assert_eq!(
            retry_state(7, "POS_STRIPE_SALE_MISSING", 1_000, 2_000),
            "pending"
        );
        assert_eq!(retry_at(0, 2_000), 32_000);
        assert_eq!(retry_at(1, 2_000), 62_000);
        assert_eq!(retry_at(9, 2_000), 2_000 + 30_000 * 64);
    }

    #[test]
    fn retry_goes_exception_at_attempt_limit() {
        assert_eq!(
            retry_state(8, "POS_STRIPE_SALE_MISSING", 1_000, 2_000),
            "exception"
        );
    }

    #[test]
    fn retry_goes_exception_for_terminal_code_and_age() {
        assert_eq!(
            retry_state(1, "PERMISSION_REQUIRED", 1_000, 2_000),
            "exception"
        );
        assert_eq!(
            retry_state(1, "POS_STRIPE_SALE_MISSING", 0, 23 * 60 * 60 * 1000),
            "exception"
        );
        assert_eq!(
            retry_state(1, "POS_STRIPE_SALE_MISSING", 0, 23 * 60 * 60 * 1000 - 1),
            "pending"
        );
    }

    #[test]
    fn command_code_keeps_business_code() {
        assert_eq!(
            command_code(PgTransactionError::Business(BusinessError::new(
                FailureKind::Conflict,
                "POS_PERIOD_CLOSED",
                "Open the Finance period for this business date.",
            ))),
            "POS_PERIOD_CLOSED"
        );
        assert_eq!(
            command_code(PgTransactionError::Persistence(PersistenceError::new(
                "DATABASE_UNAVAILABLE"
            ))),
            "POS_STRIPE_COMMAND_FAILED"
        );
    }

    #[test]
    fn unpaid_poll_ages_into_exception() {
        let max_age = 23 * 60 * 60 * 1000;
        assert_eq!(unpaid_retry_state(1, 0, max_age - 1), "pending");
        assert_eq!(unpaid_retry_state(1, 0, max_age), "exception");
        assert_eq!(unpaid_retry_state(8, 0, 1_000), "exception");
    }
}
