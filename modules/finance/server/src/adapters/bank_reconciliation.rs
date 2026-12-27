//! Native Finance bank statement import and manual payment reconciliation.
//! The caller owns the Holding transaction, current IAM and purchase witness;
//! this adapter owns the Finance source facts, command receipt and effects.
use super::postgres_inventory_consumption::quote;
use crate::{
    application::journal::FinanceActor,
    domain::{
        company_money::{FinanceCollation, ManualRate, functional_fx_evidence},
        journal::{JournalError, convert_at_fx, functional_fx_micros, journal_minor},
    },
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankImportRow {
    pub external_id: String,
    pub transaction_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub amount: String,
    pub currency: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankImportInput {
    pub bank_account: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closing_fx_rate: Option<String>,
    pub source_hash: String,
    pub rows: Vec<BankImportRow>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BankReconcileInput {
    pub expected_version: i64,
    pub matched_type: String,
    pub matched_id: String,
    pub proof: String,
}
fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}
fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}
fn journal_error(error: JournalError) -> Error {
    BusinessError::new(
        error.kind,
        error.code,
        "The bank statement amount is invalid.",
    )
    .into()
}
async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}
pub async fn lock_bank_reconciliation_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_bank_match_targets,finance_bank_transactions,finance_bank_statements,\
         finance_accounts,finance_charts,company_currency_scales,company_fx_rates,\
         finance_journals,finance_journal_lines,finance_payments,command_receipts,audit_events,outbox_events IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}
fn digest<T: Serialize>(value: &T) -> Result<String, Error> {
    let text =
        serde_json::to_string(value).map_err(|_| invalid("INVALID_REQUEST", "Invalid request."))?;
    Ok(format!("{:x}", Sha256::digest(text.as_bytes())))
}
fn receipt_hash(
    actor: &FinanceActor,
    operation: &str,
    record_id: &str,
    legacy: &str,
) -> Result<String, Error> {
    digest(&json!({
        "actor": actor.user_id.as_str(),
        "assignment": actor.assignment_id.as_str(),
        "holding": actor.holding_id.as_str(),
        "company": actor.company_id.as_str(),
        "operation": operation,
        "recordId": record_id,
        "inputHash": legacy,
    }))
}
fn receipt_ok(
    stored_operation: &str,
    stored_actor: &str,
    stored_company: Option<&str>,
    stored_record: &str,
    stored_hash: &str,
    actor: &FinanceActor,
    operation: &str,
    record_id: &str,
    hash: &str,
    legacy: &str,
) -> bool {
    stored_operation == operation
        && stored_actor == actor.user_id.as_str()
        && stored_company == Some(actor.company_id.as_str())
        && stored_record == record_id
        && (stored_hash == hash || stored_hash == legacy)
}
async fn money_scale(c: &mut PgConnection, company: &str, currency: &str) -> Result<(), Error> {
    let scale: Option<i16> = sqlx::query_scalar(
        "SELECT scale FROM company_currency_scales WHERE company_id=$1 AND currency=$2",
    )
    .bind(company)
    .bind(currency)
    .fetch_optional(&mut *c)
    .await?;
    if scale.is_some_and(|scale| scale != 2) {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals.",
        ));
    }
    Ok(())
}
async fn account(
    c: &mut PgConnection,
    actor: &FinanceActor,
    id: &str,
) -> Result<(Value, String, String), Error> {
    let row = sqlx::query(
        "SELECT to_jsonb(a) account,c.base_currency FROM finance_accounts a \
         JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=a.company_id \
         WHERE a.id=$1 AND a.company_id=$2 AND a.category='asset' \
         AND a.control_kind IN ('none','bank') AND a.status='active' AND c.status='active' FOR SHARE OF a,c",
    )
    .bind(id)
    .bind(actor.company_id.as_str())
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| invalid("BANK_ACCOUNT_INVALID", "Select an active cash or bank account from the primary book. Secondary books use the same business statement."))?;
    let account: Value = row.try_get("account")?;
    Ok((
        account.clone(),
        row.try_get::<String, _>("base_currency")?,
        account["currency"].as_str().unwrap_or_default().to_owned(),
    ))
}
async fn fx_rate(
    c: &mut PgConnection,
    actor: &FinanceActor,
    currency: &str,
    base: &str,
    date: &str,
    explicit: Option<&str>,
) -> Result<i64, Error> {
    if let Some(value) = explicit.filter(|value| !value.is_empty()) {
        return functional_fx_micros(currency, base, Some(value)).map_err(journal_error);
    }
    let quotes = (
        quote(c, &actor.company_id, currency).await?,
        quote(c, &actor.company_id, base).await?,
    );
    let rates = quotes
        .0
        .rates
        .iter()
        .chain(quotes.1.rates.iter())
        .map(|row| {
            Ok(ManualRate {
                id: row["id"]
                    .as_str()
                    .ok_or_else(|| {
                        invalid(
                            "FX_RATE_UNAVAILABLE",
                            "Confirm company manual USD rates before posting.",
                        )
                    })?
                    .into(),
                currency: row["currency"]
                    .as_str()
                    .ok_or_else(|| {
                        invalid(
                            "FX_RATE_UNAVAILABLE",
                            "Confirm company manual USD rates before posting.",
                        )
                    })?
                    .into(),
                effective_date: row["effective_date"]
                    .as_str()
                    .ok_or_else(|| {
                        invalid(
                            "FX_RATE_UNAVAILABLE",
                            "Confirm company manual USD rates before posting.",
                        )
                    })?
                    .into(),
                currency_per_usd: row["currency_per_usd"]
                    .as_str()
                    .ok_or_else(|| {
                        invalid(
                            "FX_RATE_UNAVAILABLE",
                            "Confirm company manual USD rates before posting.",
                        )
                    })?
                    .into(),
                confirmed_at: row["confirmed_at"].as_i64().ok_or_else(|| {
                    invalid(
                        "FX_RATE_UNAVAILABLE",
                        "Confirm company manual USD rates before posting.",
                    )
                })?,
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let evidence = functional_fx_evidence(
        &rates,
        currency,
        base,
        date,
        &FinanceCollation::english().map_err(|_| {
            invalid(
                "FX_RATE_UNAVAILABLE",
                "Confirm company manual USD rates before posting.",
            )
        })?,
    )
    .map_err(journal_error)?;
    Ok(evidence.micros)
}
async fn receipt(
    c: &mut PgConnection,
    actor: &FinanceActor,
    key: &str,
    operation: &str,
    record_id: &str,
    hash: &str,
    legacy: &str,
) -> Result<Option<Value>, Error> {
    let row = sqlx::query(
        "SELECT operation,actor_id,request_hash,record_id,result_json,authority_json \
         FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(key)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let authority: Option<String> = row.try_get("authority_json")?;
    let company = authority
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| {
            value
                .get("companyId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        });
    let stored_operation: String = row.try_get("operation")?;
    let stored_actor: String = row.try_get("actor_id")?;
    let stored_record: String = row.try_get("record_id")?;
    let stored_hash: String = row.try_get("request_hash")?;
    if !receipt_ok(
        &stored_operation,
        &stored_actor,
        company.as_deref(),
        &stored_record,
        &stored_hash,
        actor,
        operation,
        record_id,
        hash,
        legacy,
    ) {
        return Err(conflict(
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        ));
    }
    let raw: Option<String> = row.try_get("result_json")?;
    raw.and_then(|value| serde_json::from_str(&value).ok())
        .map(Some)
        .ok_or_else(|| {
            conflict(
                "IDEMPOTENCY_CONFLICT",
                "The retained result is unavailable.",
            )
        })
}
struct ReceiptSave<'a> {
    actor: &'a FinanceActor,
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    hash: &'a str,
    result: &'a Value,
    now: i64,
}

async fn save_receipt(c: &mut PgConnection, p: &ReceiptSave<'_>) -> Result<(), Error> {
    let ReceiptSave {
        actor,
        key,
        operation,
        record_id,
        hash,
        result,
        now,
    } = *p;
    let inserted = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json)\
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor.user_id.as_str())
    .bind(hash)
    .bind(record_id)
    .bind(result.to_string())
    .bind(now)
    .bind(json!({"companyId":actor.company_id.as_str()}).to_string())
    .execute(&mut *c)
    .await?
    .rows_affected()
        == 1;
    if !inserted {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at)\
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,'execute',$9)",
    )
    .bind(format!("audit-{key}"))
    .bind(key)
    .bind(actor.user_id.as_str())
    .bind(actor.assignment_id.as_str())
    .bind(operation)
    .bind(if operation == "finance.bank.import" { "bank_statement" } else { "bank_transaction" })
    .bind(record_id)
    .bind(1_i64)
    .bind(now)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at)\
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("outbox-{key}"))
    .bind(key)
    .bind(format!("{operation}.v1"))
    .bind(if operation == "finance.bank.import" { "bank_statement" } else { "bank_transaction" })
    .bind(record_id)
    .bind(1_i64)
    .bind(result.to_string())
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}
pub struct PreparedBankImport {
    actor: FinanceActor,
    key: String,
    input: BankImportInput,
    amounts: Vec<i64>,
    opening: i64,
    closing: i64,
    rate: i64,
    base_closing: i64,
    hash: String,
    at: i64,
    replay: Option<Value>,
}
impl PreparedBankImport {
    pub fn statement_id(&self) -> String {
        format!("statement-{}", self.key)
    }
    pub async fn persist(self, c: &mut PgConnection) -> Result<Value, Error> {
        if let Some(replay) = self.replay {
            return Ok(replay);
        }
        let id = self.statement_id();
        let bound = receipt_hash(&self.actor, "finance.bank.import", &id, &self.hash)?;
        let result = json!({
            "id": id,
            "status": "imported",
            "version": 1,
            "rows": self.input.rows.len(),
            "imported": self.input.rows.len(),
            "openingMinor": self.opening,
            "closingMinor": self.closing
        });
        sqlx::query(
            "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,\
             opening_minor,closing_minor,closing_fx_rate_micros,base_closing_minor,source_hash,imported_by,created_at)\
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
        )
        .bind(&id)
        .bind(self.actor.company_id.as_str())
        .bind(&self.input.bank_account)
        .bind(&self.input.statement_number)
        .bind(&self.input.statement_date)
        .bind(self.opening)
        .bind(self.closing)
        .bind(self.rate)
        .bind(self.base_closing)
        .bind(&self.hash)
        .bind(self.actor.user_id.as_str())
        .bind(self.at)
        .execute(&mut *c)
        .await?;
        for (index, row) in self.input.rows.iter().enumerate() {
            sqlx::query(
                "INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,\
                 description,amount_minor,currency)VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(format!("bankrow-{}-{index}", self.key))
            .bind(&id)
            .bind(self.actor.company_id.as_str())
            .bind(&row.transaction_date)
            .bind(&row.external_id)
            .bind(row.description.as_deref().unwrap_or(""))
            .bind(self.amounts[index])
            .bind(row.currency.to_uppercase())
            .execute(&mut *c)
            .await?;
        }
        save_receipt(
            c,
            &ReceiptSave {
                actor: &self.actor,
                key: &self.key,
                operation: "finance.bank.import",
                record_id: &id,
                hash: &bound,
                result: &result,
                now: self.at,
            },
        )
        .await?;
        Ok(result)
    }
}
pub async fn prepare_bank_import(
    c: &mut PgConnection,
    actor: &FinanceActor,
    key: &str,
    input: &BankImportInput,
    clock: &impl Clock,
) -> Result<PreparedBankImport, Error> {
    serializable(c).await?;
    let hash = digest(input)?;
    let record_id = format!("statement-{key}");
    let bound = receipt_hash(actor, "finance.bank.import", &record_id, &hash)?;
    let replay = receipt(c, actor, key, "finance.bank.import", &record_id, &bound, &hash).await?;
    if replay.is_some() {
        return Ok(PreparedBankImport {
            actor: actor.clone(),
            key: key.into(),
            input: input.clone(),
            amounts: Vec::new(),
            opening: 0,
            closing: 0,
            rate: 1_000_000,
            base_closing: 0,
            hash,
            at: 0,
            replay,
        });
    }
    if input.rows.len() > 500 {
        return Err(invalid(
            "STATEMENT_SIZE",
            "Import at most 500 statement rows.",
        ));
    }
    let (_, base, currency) = account(c, actor, &input.bank_account).await?;
    money_scale(c, actor.company_id.as_str(), &currency).await?;
    money_scale(c, actor.company_id.as_str(), &base).await?;
    let opening = journal_minor(&input.opening, 2).map_err(journal_error)?;
    let closing = journal_minor(&input.closing, 2).map_err(journal_error)?;
    let amounts = input
        .rows
        .iter()
        .map(|row| journal_minor(&row.amount, 2).map_err(journal_error))
        .collect::<Result<Vec<_>, _>>()?;
    let total = amounts
        .iter()
        .try_fold(0_i64, |sum, amount| sum.checked_add(*amount))
        .ok_or_else(|| {
            invalid(
                "STATEMENT_UNBALANCED",
                "Opening balance plus movements must equal the closing balance.",
            )
        })?;
    if opening.checked_add(total) != Some(closing) {
        return Err(invalid(
            "STATEMENT_UNBALANCED",
            "Opening balance plus movements must equal the closing balance.",
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for row in &input.rows {
        if !seen.insert(row.external_id.clone()) {
            return Err(invalid(
                "DUPLICATE_TRANSACTION",
                "Each bank transaction needs a unique external reference.",
            ));
        }
        if row.currency.to_uppercase() != currency || row.transaction_date > input.statement_date {
            return Err(invalid(
                "STATEMENT_ROW_INVALID",
                "Rows must use the bank account currency and cannot follow the statement date.",
            ));
        }
    }
    let duplicate: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_bank_statements WHERE company_id=$1 AND bank_account=$2 AND (statement_number=$3 OR source_hash=$4))",
    )
    .bind(actor.company_id.as_str())
    .bind(&input.bank_account)
    .bind(&input.statement_number)
    .bind(&hash)
    .fetch_one(&mut *c)
    .await?;
    if duplicate {
        return Err(conflict(
            "DUPLICATE_STATEMENT",
            "This statement was already imported.",
        ));
    }
    let rate = fx_rate(
        c,
        actor,
        &currency,
        &base,
        &input.statement_date,
        input.closing_fx_rate.as_deref(),
    )
    .await?;
    let base_closing = convert_at_fx(closing, rate).map_err(journal_error)?;
    let at = clock.now().get();
    if !(0..=9_007_199_254_740_991).contains(&at) {
        return Err(conflict(
            "CLOCK_INVALID",
            "The current clock is unavailable.",
        ));
    }
    Ok(PreparedBankImport {
        actor: actor.clone(),
        key: key.into(),
        input: input.clone(),
        amounts,
        opening,
        closing,
        rate,
        base_closing,
        hash,
        at,
        replay,
    })
}
pub async fn reconcile_bank_transaction(
    c: &mut PgConnection,
    actor: &FinanceActor,
    key: &str,
    transaction_id: &str,
    input: &BankReconcileInput,
    clock: &impl Clock,
) -> Result<Value, Error> {
    reconcile_bank_transaction_inner(c, actor, key, transaction_id, input, clock, true).await
}
/// Ledger-owned variant: the enclosing `PgCommandLedger` already owns the
/// receipt, so this path must not query or write another one.
pub async fn apply_bank_reconciliation(
    c: &mut PgConnection,
    actor: &FinanceActor,
    key: &str,
    transaction_id: &str,
    input: &BankReconcileInput,
    clock: &impl Clock,
) -> Result<Value, Error> {
    reconcile_bank_transaction_inner(c, actor, key, transaction_id, input, clock, false).await
}
async fn reconcile_bank_transaction_inner(
    c: &mut PgConnection,
    actor: &FinanceActor,
    key: &str,
    transaction_id: &str,
    input: &BankReconcileInput,
    clock: &impl Clock,
    record_effects: bool,
) -> Result<Value, Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_bank_match_targets IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    if input.matched_type != "payment"
        || input.proof.trim().is_empty()
        || input.expected_version < 1
    {
        return Err(invalid(
            "MATCH_INPUT_INVALID",
            "Select a posted payment and provide review evidence.",
        ));
    }
    let hash = digest(input)?;
    let bound = receipt_hash(actor, "finance.bank.reconcile", transaction_id, &hash)?;
    if record_effects
        && let Some(replay) =
            receipt(c, actor, key, "finance.bank.reconcile", transaction_id, &bound, &hash).await?
    {
        return Ok(replay);
    }
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_bank_transactions t \
         JOIN finance_bank_statements s ON s.id=t.statement_id AND s.company_id=t.company_id \
         JOIN finance_payments p ON p.id=$1 AND p.company_id=t.company_id \
         JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
         WHERE t.id=$2 AND t.company_id=$3 AND t.version=$4 AND t.match_status IN ('unmatched','proposed') \
         AND p.currency=t.currency AND p.bank_account=s.bank_account AND p.status IN ('released','settled') \
         AND j.status='posted' AND t.amount_minor=CASE WHEN p.kind='receipt' THEN p.amount_minor ELSE -(p.amount_minor-p.withheld_minor) END)",
    )
    .bind(&input.matched_id)
    .bind(transaction_id)
    .bind(actor.company_id.as_str())
    .bind(input.expected_version)
    .fetch_one(&mut *c)
    .await?;
    if !valid {
        return Err(conflict(
            "BANK_EVIDENCE_CHANGED",
            "Match the exact released payment and unmatched bank row.",
        ));
    }
    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_bank_transactions t \
         JOIN finance_payments p ON p.id=$2 AND p.company_id=t.company_id \
         WHERE t.company_id=$1 AND t.match_status='matched' \
           AND ((t.matched_type='payment' AND t.matched_id=p.id) \
             OR (t.matched_type='journal' AND t.matched_id=p.journal_id)))",
    )
    .bind(actor.company_id.as_str())
    .bind(&input.matched_id)
    .fetch_one(&mut *c)
    .await?;
    if already {
        return Err(conflict(
            "PAYMENT_ALREADY_MATCHED",
            "This payment already has a confirmed bank match.",
        ));
    }
    let grouped: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_bank_match_targets t \
         JOIN finance_journal_lines l ON l.id=t.journal_line_id \
         JOIN finance_payments p ON p.journal_id=l.journal_id \
         WHERE p.id=$1 AND p.company_id=$2)",
    )
    .bind(&input.matched_id)
    .bind(actor.company_id.as_str())
    .fetch_one(&mut *c)
    .await?;
    if grouped {
        return Err(conflict(
            "PAYMENT_ALREADY_MATCHED",
            "This payment already has a confirmed bank match.",
        ));
    }
    let at = clock.now().get();
    let result = json!({
        "id": transaction_id,
        "status": "matched",
        "version": input.expected_version + 1,
        "matchedType": "payment",
        "matchedId": input.matched_id
    });
    let updated = sqlx::query(
        "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=$1,version=version+1 \
         WHERE id=$2 AND company_id=$3 AND version=$4 AND match_status IN ('unmatched','proposed')",
    )
    .bind(&input.matched_id)
    .bind(transaction_id)
    .bind(actor.company_id.as_str())
    .bind(input.expected_version)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "BANK_EVIDENCE_CHANGED",
            "The bank row changed. Refresh before reconciling.",
        ));
    }
    if record_effects {
        save_receipt(
            c,
            &ReceiptSave {
                actor,
                key,
                operation: "finance.bank.reconcile",
                record_id: transaction_id,
                hash: &bound,
                result: &result,
                now: at,
            },
        )
        .await?;
    }
    Ok(result)
}
pub async fn read_bank_workspace(
    c: &mut PgConnection,
    actor: &FinanceActor,
    limit: i64,
) -> Result<Value, Error> {
    serializable(c).await?;
    let limit = limit.clamp(1, 200);
    let statements: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(s) FROM finance_bank_statements s WHERE s.company_id=$1 ORDER BY s.statement_date DESC,s.id DESC LIMIT $2",
    )
    .bind(actor.company_id.as_str())
    .bind(limit)
    .fetch_all(&mut *c)
    .await?;
    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM finance_bank_transactions t \
         JOIN finance_bank_statements s ON s.id=t.statement_id AND s.company_id=t.company_id \
         WHERE t.company_id=$1 ORDER BY t.transaction_date DESC,t.id DESC LIMIT $2",
    )
    .bind(actor.company_id.as_str())
    .bind(limit)
    .fetch_all(&mut *c)
    .await?;
    let payments: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(p) FROM finance_payments p JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
         WHERE p.company_id=$1 AND p.status IN ('released','settled') AND j.status='posted' \
         AND NOT EXISTS(SELECT 1 FROM finance_bank_transactions t WHERE t.company_id=p.company_id AND t.matched_type='payment' AND t.matched_id=p.id AND t.match_status='matched') \
         AND NOT EXISTS(SELECT 1 FROM finance_bank_transactions t \
           WHERE t.company_id=p.company_id AND t.matched_type='journal' \
           AND t.matched_id=p.journal_id AND t.match_status='matched') \
         AND NOT EXISTS(SELECT 1 FROM finance_bank_match_targets target \
           JOIN finance_journal_lines line ON line.id=target.journal_line_id \
           WHERE line.journal_id=p.journal_id) \
         ORDER BY p.payment_date DESC,p.id DESC LIMIT $2",
    )
    .bind(actor.company_id.as_str())
    .bind(limit)
    .fetch_all(&mut *c)
    .await?;
    Ok(json!({"statements":statements,"transactions":rows,"payments":payments}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn import_input() -> BankImportInput {
        BankImportInput {
            bank_account: "bank".into(),
            statement_number: "ST-1".into(),
            statement_date: "2026-01-31".into(),
            opening: "0.00".into(),
            closing: "15.00".into(),
            closing_fx_rate: Some("1.0".into()),
            source_hash: "hash-1".into(),
            rows: vec![BankImportRow {
                external_id: "EXT-1".into(),
                transaction_date: "2026-01-05".into(),
                description: Some("Customer settlement".into()),
                amount: "15.00".into(),
                currency: "THB".into(),
            }],
        }
    }

    #[test]
    fn import_input_serializes_exact_camel_case_body() {
        assert_eq!(
            serde_json::to_string(&import_input()).unwrap(),
            r#"{"bankAccount":"bank","statementNumber":"ST-1","statementDate":"2026-01-31","opening":"0.00","closing":"15.00","closingFxRate":"1.0","sourceHash":"hash-1","rows":[{"externalId":"EXT-1","transactionDate":"2026-01-05","description":"Customer settlement","amount":"15.00","currency":"THB"}]}"#
        );
    }

    #[test]
    fn import_input_omits_none_optionals() {
        let mut input = import_input();
        input.closing_fx_rate = None;
        input.rows[0].description = None;
        assert_eq!(
            serde_json::to_string(&input).unwrap(),
            r#"{"bankAccount":"bank","statementNumber":"ST-1","statementDate":"2026-01-31","opening":"0.00","closing":"15.00","sourceHash":"hash-1","rows":[{"externalId":"EXT-1","transactionDate":"2026-01-05","amount":"15.00","currency":"THB"}]}"#
        );
    }

    #[test]
    fn import_input_deserializes_ts_body_and_ignores_unknown_fields() {
        let input: BankImportInput = serde_json::from_str(
            r#"{"settlementPaymentId":"pay-1","bankAccount":"bank","statementNumber":"ST-1","statementDate":"2026-01-31","opening":"0.00","closing":"15.00","sourceHash":"hash-1","rows":[{"externalId":"EXT-1","transactionDate":"2026-01-05","amount":"15.00","currency":"THB"}]}"#,
        )
        .unwrap();
        assert_eq!(input.bank_account, "bank");
        assert_eq!(input.closing_fx_rate, None);
        assert_eq!(input.rows[0].description, None);
    }

    #[test]
    fn reconcile_input_round_trips_exact_body_and_ignores_attachments() {
        let input: BankReconcileInput = serde_json::from_str(
            r#"{"expectedVersion":1,"matchedType":"payment","matchedId":"bank-payment","proof":"Reviewed the statement row against the released receipt.","attachmentSetIds":[]}"#,
        )
        .unwrap();
        assert_eq!(input.expected_version, 1);
        assert_eq!(input.matched_type, "payment");
        assert_eq!(input.matched_id, "bank-payment");
        assert_eq!(
            serde_json::to_string(&input).unwrap(),
            r#"{"expectedVersion":1,"matchedType":"payment","matchedId":"bank-payment","proof":"Reviewed the statement row against the released receipt."}"#
        );
    }

    #[test]
    fn digest_is_sha256_of_the_exact_serialized_input() {
        let input = import_input();
        let literal = r#"{"bankAccount":"bank","statementNumber":"ST-1","statementDate":"2026-01-31","opening":"0.00","closing":"15.00","closingFxRate":"1.0","sourceHash":"hash-1","rows":[{"externalId":"EXT-1","transactionDate":"2026-01-05","description":"Customer settlement","amount":"15.00","currency":"THB"}]}"#;
        let expected = format!("{:x}", Sha256::digest(literal.as_bytes()));
        assert_eq!(digest(&input).unwrap(), expected);
        assert_eq!(expected.len(), 64);
        let mut changed = import_input();
        changed.source_hash = "hash-2".into();
        assert_ne!(digest(&changed).unwrap(), expected);
    }

    fn actor(user: &str, holding: &str, company: &str, assignment: &str) -> FinanceActor {
        FinanceActor {
            user_id: UserId::new(user).unwrap(),
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
            assignment_id: AssignmentId::new(assignment).unwrap(),
        }
    }

    #[test]
    fn receipt_hash_binds_actor_tenant_operation_and_record() {
        let base = actor("fixture-a", "h001", "company", "bank-fixture");
        let hash = receipt_hash(&base, "finance.bank.reconcile", "bankrow-1", "legacy").unwrap();
        assert_eq!(
            hash,
            receipt_hash(&base, "finance.bank.reconcile", "bankrow-1", "legacy").unwrap()
        );
        assert_ne!(hash, "legacy");
        assert_ne!(
            hash,
            receipt_hash(
                &actor("fixture-b", "h001", "company", "bank-fixture"),
                "finance.bank.reconcile",
                "bankrow-1",
                "legacy"
            )
            .unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(
                &actor("fixture-a", "h002", "company", "bank-fixture"),
                "finance.bank.reconcile",
                "bankrow-1",
                "legacy"
            )
            .unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(
                &actor("fixture-a", "h001", "company2", "bank-fixture"),
                "finance.bank.reconcile",
                "bankrow-1",
                "legacy"
            )
            .unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(
                &actor("fixture-a", "h001", "company", "bank-fixture2"),
                "finance.bank.reconcile",
                "bankrow-1",
                "legacy"
            )
            .unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(&base, "finance.bank.import", "bankrow-1", "legacy").unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(&base, "finance.bank.reconcile", "bankrow-2", "legacy").unwrap()
        );
        assert_ne!(
            hash,
            receipt_hash(&base, "finance.bank.reconcile", "bankrow-1", "legacy2").unwrap()
        );
    }

    #[test]
    fn receipt_ok_requires_the_stored_scope_and_a_bound_or_legacy_hash() {
        let base = actor("fixture-a", "h001", "company", "bank-fixture");
        let bound = receipt_hash(&base, "finance.bank.reconcile", "bankrow-1", "legacy").unwrap();
        let ok = |operation: &str,
                  stored_actor: &str,
                  stored_company: Option<&str>,
                  stored_record: &str,
                  stored_hash: &str| {
            receipt_ok(
                operation,
                stored_actor,
                stored_company,
                stored_record,
                stored_hash,
                &base,
                "finance.bank.reconcile",
                "bankrow-1",
                &bound,
                "legacy",
            )
        };
        assert!(ok("finance.bank.reconcile", "fixture-a", Some("company"), "bankrow-1", &bound));
        assert!(ok("finance.bank.reconcile", "fixture-a", Some("company"), "bankrow-1", "legacy"));
        assert!(!ok("finance.bank.import", "fixture-a", Some("company"), "bankrow-1", &bound));
        assert!(!ok("finance.bank.reconcile", "fixture-b", Some("company"), "bankrow-1", &bound));
        assert!(!ok("finance.bank.reconcile", "fixture-a", Some("company2"), "bankrow-1", &bound));
        assert!(!ok("finance.bank.reconcile", "fixture-a", None, "bankrow-1", &bound));
        assert!(!ok("finance.bank.reconcile", "fixture-a", Some("company"), "bankrow-2", &bound));
        assert!(!ok("finance.bank.reconcile", "fixture-a", Some("company"), "bankrow-1", "other"));
    }

    #[test]
    fn invalid_and_conflict_carry_exact_code_message_and_kind() {
        let PgTransactionError::Business(size) =
            invalid("STATEMENT_SIZE", "Import at most 500 statement rows.")
        else {
            panic!("expected business error");
        };
        assert_eq!(
            (size.kind, size.code, size.message),
            (
                FailureKind::InvalidInput,
                "STATEMENT_SIZE",
                "Import at most 500 statement rows."
            )
        );
        let PgTransactionError::Business(account) = invalid(
            "BANK_ACCOUNT_INVALID",
            "Select an active cash or bank account from the primary book. Secondary books use the same business statement.",
        ) else {
            panic!("expected business error");
        };
        assert_eq!(
            (account.kind, account.code, account.message),
            (
                FailureKind::InvalidInput,
                "BANK_ACCOUNT_INVALID",
                "Select an active cash or bank account from the primary book. Secondary books use the same business statement."
            )
        );
        let PgTransactionError::Business(duplicate) = conflict(
            "DUPLICATE_STATEMENT",
            "This statement was already imported.",
        ) else {
            panic!("expected business error");
        };
        assert_eq!(
            (duplicate.kind, duplicate.code, duplicate.message),
            (
                FailureKind::Conflict,
                "DUPLICATE_STATEMENT",
                "This statement was already imported."
            )
        );
    }

    #[test]
    fn journal_error_remaps_to_the_bank_amount_message() {
        let original = journal_minor("not-money", 2).unwrap_err();
        let PgTransactionError::Business(error) = journal_error(original.clone()) else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, original.kind);
        assert_eq!(error.code, original.code);
        assert_eq!(error.message, "The bank statement amount is invalid.");
    }

    #[test]
    fn statement_id_is_bound_to_the_command_key() {
        let plan = PreparedBankImport {
            actor: FinanceActor {
                user_id: UserId::new("fixture-a").unwrap(),
                holding_id: HoldingId::new("h001").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: AssignmentId::new("bank-fixture").unwrap(),
            },
            key: "bank-import-1".into(),
            input: import_input(),
            amounts: Vec::new(),
            opening: 0,
            closing: 0,
            rate: 1_000_000,
            base_closing: 0,
            hash: "hash".into(),
            at: 0,
            replay: None,
        };
        assert_eq!(plan.statement_id(), "statement-bank-import-1");
    }
}
