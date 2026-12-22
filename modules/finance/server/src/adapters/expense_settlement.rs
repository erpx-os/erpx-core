//! Finance-owned expense settlement effects for the native R3
//! expenses command core: Rust ports of the retained TS semantics in
//! `adapters/expense-native-effects.ts` (`preparePostedMoney`,
//! `postPayableInvoice`, `retainEmployeeParty`,
//! `prepareReversalMoney`, `retainReversalJournal`,
//! `retainReversalLines`, `markJournalReversed`,
//! `voidExpenseInvoice`), the posting preparation in
//! `adapters/expenses.ts` (`nativeExpensePostingPreparation`), the
//! reversal preparation (`originalNativeExpenseReversal`), and the
//! payable branch of Commerce `prepareInvoiceSettlement`
//! (`application/commerce.ts`) as consumed by TS expense payment
//! confirmation (`adapters/expense-payments.ts`).
//!
//! Every fn runs on the caller's transaction (the R3 command unit);
//! nothing commits here. Ledger, replay, row locks, expense/draft
//! updates and version bumps stay in the people-payroll command
//! core. Journal persistence goes through the landed
//! `PgJournalPreparation` + `PgJournalStore` pair; money evidence
//! through `prepare_money_snapshot`, with every public fn taking
//! `lock_money_snapshot_sources` before its first snapshot (the
//! snapshot unit refuses to quote unfenced); single owner writes through
//! the allow-listed `finance_owner_write` kinds, executed verbatim
//! on this connection (the composition `exec_finance_kind`
//! precedent).
//!
//! Prep notes (see lane N295 REPORT.md for the full risk list):
//! the journal authority below asserts Company scope only — the
//! landing composition binding must revalidate through the sealed
//! authorizer context, as the payroll journal authority does.
//! Posting guards owned by TS staged guards (expense account,
//! receipt, supplier payee, open period on post) stay with the
//! command core's plan gates where they exist; gaps are flagged
//! in the report, not silently invented here.
use super::company_money_read::company_currency_scale;
use super::finance_owner_write::statement_sql;
use super::money_snapshot::{
    MoneySnapshotInput, lock_money_snapshot_sources, prepare_money_snapshot,
};
use super::postgres_journal::PgJournalStore;
use super::postgres_journal_facts::{PgJournalPreparation, embedded_currency_rules};
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalStatus, prepare_journal,
};
use crate::domain::company_money::FinanceCollation;
use crate::domain::journal::{JournalError, JournalLineInput};
use crate::domain::money::units_to_decimal;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis, UserId,
};
use num_bigint::BigInt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::future::Future;

type Result<T> = std::result::Result<T, BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_SETTLEMENT_PORT_UNAVAILABLE",
        "The Finance expense-settlement port is unavailable.",
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn journal_error(error: PgTransactionError<JournalError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => {
            // BusinessError messages are static; keep the retained
            // code/kind and the landed preparation message shapes.
            let message = match error.code {
                "PERIOD_NOT_FOUND" => "Accounting period not found.",
                "DATE_OUTSIDE_PERIOD" => "Entry date is outside the accounting period.",
                "PERIOD_CLOSED" => "The accounting period is closed.",
                _ => "The Finance journal request was rejected.",
            };
            BusinessError::new(error.kind, error.code, message)
        }
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn money_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// Company-scope journal authority (prep): the landed preparation
/// ports still enforce chart/period/account/FX facts on this
/// transaction; Identity revalidation is the composition binding's
/// duty at landing (see module docs).
struct ExpenseJournalAuthority {
    company_id: String,
}

impl JournalAuthority for ExpenseJournalAuthority {
    type Error = PgTransactionError<JournalError>;

    fn authorize(
        &mut self,
        actor: &FinanceActor,
        _draft: &JournalDraft,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send {
        let expected = self.company_id.clone();
        let actual = actor.company_id.as_str().to_owned();
        async move {
            if actual == expected {
                Ok(())
            } else {
                Err(JournalError {
                    kind: FailureKind::Forbidden,
                    code: "JOURNAL_SCOPE_MISMATCH",
                    message: "The journal facts belong to another Company.".to_owned(),
                }
                .into())
            }
        }
    }
}

/// Renumber a `?`-placeholder owner plan to `$n` binds (the
/// composition `exec_finance_kind` precedent).
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for character in plan_sql.chars() {
        if character == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(character);
        }
    }
    out
}

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    query = query.persistent(false);
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Bool(flag) => query.bind(*flag),
            Value::Null => query.bind(Option::<i64>::None),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

/// Execute one allow-listed Finance owner-write kind verbatim.
async fn exec_kind(connection: &mut PgConnection, kind: &str, values: Vec<Value>) -> Result<u64> {
    let sql = statement_sql(kind, values.len()).ok_or_else(unavailable)?;
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let sql = renumbered(&sql);
    let result = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &values)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn minor_decimal(minor: i64) -> Result<String> {
    units_to_decimal(&BigInt::from(minor), 2).map_err(|_| unavailable())
}

/// Retained `requireFinanceMoneyScale`: the resolved Company/ISO
/// scale must exist and be exactly two (posting + fresh reversal
/// money only; confirmation snapshots carry no such gate in TS).
async fn require_two_scale(
    connection: &mut PgConnection,
    company_id: &str,
    currency: &str,
) -> Result<()> {
    let configured = company_currency_scale(connection, company_id, currency)
        .await
        .map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let scale = rules.scale(currency, configured).map_err(|_| {
        invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency minor units.",
        )
    })?;
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals.",
        ));
    }
    Ok(())
}

/// Take the Finance money fences on the caller's unit before its
/// first money snapshot (the supplier-batch precedent in this
/// owner): `prepare_money_snapshot`'s unit requires the scale, rate
/// and snapshot tables locked, and a NOWAIT conflict surfaces as
/// unavailable here, like every other persistence failure on this
/// port. Callers retry the whole unit.
async fn lock_money(connection: &mut PgConnection) -> Result<()> {
    lock_money_snapshot_sources(connection)
        .await
        .map_err(money_error)
}

fn expense_active(row: Option<Option<i64>>) -> bool {
    matches!(row, Some(None))
}

async fn require_expense_active(
    connection: &mut PgConnection,
    company_id: &str,
    expense_id: &str,
    code: &'static str,
) -> Result<()> {
    let row = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT cancelled_at FROM finance_expenses WHERE id=$1 AND company_id=$2",
    )
    .bind(expense_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if expense_active(row) {
        Ok(())
    } else {
        Err(conflict(
            code,
            "This expense changed. Reload to review the current version.",
        ))
    }
}

fn posting_facts(
    row: Option<(Option<i64>, String, Option<String>)>,
) -> Result<(String, Option<String>)> {
    match row {
        Some((cancelled_at, request_kind, payee_party_id))
            if expense_active(Some(cancelled_at)) =>
        {
            Ok((request_kind, payee_party_id))
        }
        _ => Err(conflict(
            "EXPENSE_CHANGED",
            "This expense changed. Reload to review the current version.",
        )),
    }
}

struct SnapshotArgs<'a> {
    company: &'a CompanyId,
    now: i64,
    source_type: &'a str,
    source_id: &'a str,
    amount_kind: &'a str,
    transaction_date: &'a str,
    currency: &'a str,
    amount_units: i64,
    scale_pin: Option<i64>,
}

async fn snapshot(connection: &mut PgConnection, args: SnapshotArgs<'_>) -> Result<()> {
    let SnapshotArgs {
        company,
        now,
        source_type,
        source_id,
        amount_kind,
        transaction_date,
        currency,
        amount_units,
        scale_pin,
    } = args;
    let clock = FixedClock(TimestampMillis::new(now));
    let prepared = prepare_money_snapshot(
        connection,
        company,
        MoneySnapshotInput {
            source_type: source_type.to_owned(),
            source_id: source_id.to_owned(),
            amount_kind: amount_kind.to_owned(),
            transaction_date: transaction_date.to_owned(),
            currency: currency.to_owned(),
            currency_scale: scale_pin,
            amount_units,
        },
        &clock,
    )
    .await
    .map_err(money_error)?;
    prepared.persist(connection).await.map_err(money_error)?;
    Ok(())
}

struct PersistJournal<'a> {
    holding_id: &'a str,
    company_id: &'a str,
    actor_user_id: &'a str,
    assignment_id: &'a str,
    command_id: &'a str,
    now: i64,
    draft: JournalDraft,
}

async fn persist_posted_journal(
    connection: &mut PgConnection,
    args: PersistJournal<'_>,
) -> Result<String> {
    let PersistJournal {
        holding_id,
        company_id,
        actor_user_id,
        assignment_id,
        command_id,
        now,
        draft,
    } = args;
    let holding = HoldingId::new(holding_id).map_err(|_| unavailable())?;
    let company = CompanyId::new(company_id).map_err(|_| unavailable())?;
    let actor = FinanceActor {
        user_id: UserId::new(actor_user_id).map_err(|_| unavailable())?,
        holding_id: holding.clone(),
        company_id: company.clone(),
        assignment_id: AssignmentId::new(assignment_id).map_err(|_| unavailable())?,
    };
    let key = CommandKey::new(command_id).map_err(|_| unavailable())?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let collation = FinanceCollation::english().map_err(|_| unavailable())?;
    let clock = FixedClock(TimestampMillis::new(now));
    let mut authority = ExpenseJournalAuthority {
        company_id: company_id.to_owned(),
    };
    let journal_id = {
        let mut ports = PgJournalPreparation::new(
            connection,
            &actor,
            &mut authority,
            &clock,
            &rules,
            &collation,
        )
        .map_err(journal_error)?;
        let plan = prepare_journal(&mut ports, &actor, &draft, &key, JournalStatus::Posted)
            .await
            .map_err(journal_error)?;
        let id = plan.result().id.clone();
        PgJournalStore::new(holding, company, connection)
            .persist(&plan)
            .await
            .map_err(journal_error)?;
        id
    };
    Ok(journal_id)
}

// ---------------------------------------------------------------------------
// Payable read (retained `people_payroll_rd_expense_payment_claim_invoice`
// facts behind the R3 `payable` port).
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpensePayableFacts {
    pub outstanding_minor: i64,
    pub total_minor: i64,
}

/// Outstanding/total of the posted payable invoice for one expense
/// claim. The R3 port addresses the expense, so the invoice is
/// found by its retained `expense_claim` source binding.
pub async fn expense_payable(
    connection: &mut PgConnection,
    company_id: &str,
    expense_id: &str,
) -> Result<Option<ExpensePayableFacts>> {
    let row = sqlx::query(
        "SELECT outstanding_minor::bigint outstanding_minor, \
         total_minor::bigint total_minor FROM finance_invoices \
         WHERE company_id=$1 AND kind='payable' \
         AND source_type='expense_claim' AND source_id=$2 \
         ORDER BY created_at,id LIMIT 1",
    )
    .bind(company_id)
    .bind(expense_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some(ExpensePayableFacts {
            outstanding_minor: row
                .try_get("outstanding_minor")
                .map_err(|_| unavailable())?,
            total_minor: row.try_get("total_minor").map_err(|_| unavailable())?,
        })),
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Post: retained journal + payable invoice + posted money.
// ---------------------------------------------------------------------------

pub struct PostExpensePayableRequest<'a> {
    pub company_id: &'a str,
    pub holding_id: &'a str,
    pub actor_user_id: &'a str,
    pub assignment_id: &'a str,
    pub expense_id: &'a str,
    pub period_id: &'a str,
    pub entry_date: &'a str,
    pub currency: &'a str,
    pub net_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub category_account_id: &'a str,
    pub person_id: &'a str,
    pub claimant_name: &'a str,
    pub merchant: &'a str,
    pub prepared_by: &'a str,
    pub approved_by: Option<&'a str>,
    pub command_id: &'a str,
    pub now: i64,
}

fn payable_invoice_number(expense_id: &str) -> String {
    let digest: String = Sha256::digest(expense_id.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("EXP-{}", digest[..24].to_uppercase())
}

fn post_journal_lines(
    category_account_id: &str,
    payable_account_id: &str,
    tax_account_id: &str,
    net_minor: i64,
    tax_minor: i64,
    total_minor: i64,
) -> Result<Vec<JournalLineInput>> {
    let mut lines = vec![
        JournalLineInput {
            account_id: category_account_id.to_owned(),
            description: None,
            debit: minor_decimal(net_minor)?,
            credit: "0".to_owned(),
            dimensions: None,
        },
        JournalLineInput {
            account_id: payable_account_id.to_owned(),
            description: None,
            debit: "0".to_owned(),
            credit: minor_decimal(total_minor)?,
            dimensions: None,
        },
    ];
    if tax_minor != 0 {
        lines.push(JournalLineInput {
            account_id: tax_account_id.to_owned(),
            description: None,
            debit: minor_decimal(tax_minor)?,
            credit: "0".to_owned(),
            dimensions: None,
        });
    }
    Ok(lines)
}

struct PostingMapping {
    chart_id: String,
    payable_account_id: String,
    input_tax_account_id: String,
}

/// Retained `people_payroll_rd_expense_posting_mapping` projection
/// (Company settings joined through the category account's chart).
async fn posting_mapping(
    connection: &mut PgConnection,
    company_id: &str,
    category_account_id: &str,
    currency: &str,
) -> Result<Option<PostingMapping>> {
    let row = sqlx::query(
        "SELECT s.chart_id chart_id,s.payable_account_id payable_account_id, \
         s.input_tax_account_id input_tax_account_id \
         FROM commerce_settings s \
         JOIN finance_accounts a ON a.chart_id=s.chart_id \
         WHERE s.company_id=$1 AND a.id=$2 AND s.currency=$3 \
         ORDER BY s.company_id,a.id LIMIT 1",
    )
    .bind(company_id)
    .bind(category_account_id)
    .bind(currency)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some(PostingMapping {
            chart_id: row.try_get("chart_id").map_err(|_| unavailable())?,
            payable_account_id: row
                .try_get("payable_account_id")
                .map_err(|_| unavailable())?,
            input_tax_account_id: row
                .try_get("input_tax_account_id")
                .map_err(|_| unavailable())?,
        })),
        None => Ok(None),
    }
}

/// Post the expense payable. Retained order: mapping resolve,
/// payee retain (employee branch), posted journal, payable
/// invoice, posted money (journal + invoice snapshots). Returns
/// `(journal_id, invoice_id)`.
pub async fn post_expense_payable(
    connection: &mut PgConnection,
    request: &PostExpensePayableRequest<'_>,
) -> Result<(String, String)> {
    let company = CompanyId::new(request.company_id).map_err(|_| unavailable())?;
    let mapping = posting_mapping(
        connection,
        request.company_id,
        request.category_account_id,
        request.currency,
    )
    .await?
    .ok_or_else(|| {
        invalid(
            "EXPENSE_MAPPING_REQUIRED",
            "Configure matching expense, tax and payable accounts for this currency.",
        )
    })?;
    // Payee facts are re-read on this transaction: the R3 posting
    // request carries the employee person but not the retained
    // request kind / supplier party split.
    let expense = sqlx::query(
        "SELECT cancelled_at,request_kind,CAST(payee_party_id AS text) payee_party_id \
         FROM finance_expenses WHERE id=$1 AND company_id=$2",
    )
    .bind(request.expense_id)
    .bind(request.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let facts = match expense {
        Some(row) => Some((
            row.try_get::<Option<i64>, _>("cancelled_at")
                .map_err(|_| unavailable())?,
            row.try_get::<String, _>("request_kind").unwrap_or_default(),
            row.try_get::<Option<String>, _>("payee_party_id")
                .map_err(|_| unavailable())?,
        )),
        None => None,
    };
    let (request_kind, supplier_payee) = posting_facts(facts)?;
    let payee = if request_kind == "payment" {
        match supplier_payee {
            Some(party) if !party.is_empty() => party,
            _ => {
                return Err(conflict(
                    "EXPENSE_CHANGED",
                    "The expense payee changed. Reload to review the current version.",
                ));
            }
        }
    } else {
        if request.person_id.is_empty() {
            return Err(conflict(
                "EXPENSE_CHANGED",
                "The expense payee changed. Reload to review the current version.",
            ));
        }
        let party = format!("expense-payee-{}", request.person_id);
        exec_kind(
            connection,
            "expense_employee_party",
            vec![
                text(&party),
                text(request.company_id),
                text(&format!("EMP-{}", request.person_id)),
                text(request.claimant_name),
                text(request.currency),
                text(request.person_id),
                Value::Number(request.now.into()),
                Value::Number(request.now.into()),
            ],
        )
        .await?;
        party
    };
    let draft = JournalDraft {
        chart_id: mapping.chart_id,
        period_id: request.period_id.to_owned(),
        entry_date: request.entry_date.to_owned(),
        currency: request.currency.to_owned(),
        fx_rate: None,
        is_opening: false,
        memo: format!(
            "Expense reimbursement · {} · {}",
            request.claimant_name, request.merchant
        ),
        source_type: "expense_claim".to_owned(),
        source_id: Some(request.expense_id.to_owned()),
        lines: post_journal_lines(
            request.category_account_id,
            &mapping.payable_account_id,
            &mapping.input_tax_account_id,
            request.net_minor,
            request.tax_minor,
            request.total_minor,
        )?,
    };
    let journal_id = persist_posted_journal(
        connection,
        PersistJournal {
            holding_id: request.holding_id,
            company_id: request.company_id,
            actor_user_id: request.actor_user_id,
            assignment_id: request.assignment_id,
            command_id: request.command_id,
            now: request.now,
            draft,
        },
    )
    .await?;
    let invoice_id = format!("expense-invoice-{}", request.expense_id);
    // Base carrying amounts start at the total (0255 backfill parity);
    // settlement decrements outstanding and base outstanding together.
    exec_kind(
        connection,
        "expense_payable_invoice",
        vec![
            text(&invoice_id),
            text(request.company_id),
            text(&payee),
            text(&payable_invoice_number(request.expense_id)),
            text(request.entry_date),
            text(request.entry_date),
            text(request.currency),
            Value::Number(request.net_minor.into()),
            Value::Number(request.tax_minor.into()),
            Value::Number(request.total_minor.into()),
            Value::Number(request.total_minor.into()),
            Value::Number(request.total_minor.into()),
            Value::Number(request.total_minor.into()),
            text(request.category_account_id),
            text(&mapping.payable_account_id),
            text(&mapping.input_tax_account_id),
            text(request.expense_id),
            text(&journal_id),
            text(request.prepared_by),
            match request.approved_by {
                Some(value) => text(value),
                None => Value::Null,
            },
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
        ],
    )
    .await?;
    require_two_scale(connection, request.company_id, request.currency).await?;
    lock_money(connection).await?;
    snapshot(
        connection,
        SnapshotArgs {
            company: &company,
            now: request.now,
            source_type: "finance_journal",
            source_id: &journal_id,
            amount_kind: "debit_total",
            transaction_date: request.entry_date,
            currency: request.currency,
            amount_units: request.total_minor,
            scale_pin: Some(2),
        },
    )
    .await?;
    snapshot(
        connection,
        SnapshotArgs {
            company: &company,
            now: request.now,
            source_type: "finance_invoice",
            source_id: &invoice_id,
            amount_kind: "total",
            transaction_date: request.entry_date,
            currency: request.currency,
            amount_units: request.total_minor,
            scale_pin: Some(2),
        },
    )
    .await?;
    Ok((journal_id, invoice_id))
}

// ---------------------------------------------------------------------------
// Confirm payment: payable branch of the retained invoice
// settlement (journal + payment + allocation + invoice balance +
// money), minus the Commerce guards the R3 core already plans.
// ---------------------------------------------------------------------------

pub struct ConfirmExpensePaymentRequest<'a> {
    pub company_id: &'a str,
    pub holding_id: &'a str,
    pub actor_user_id: &'a str,
    pub assignment_id: &'a str,
    pub expense_id: &'a str,
    pub invoice_id: &'a str,
    pub payment_date: &'a str,
    pub amount_minor: i64,
    pub reference: &'a str,
    pub command_id: &'a str,
    pub now: i64,
}

struct SettlementInvoice {
    party_id: String,
    kind: String,
    invoice_date: String,
    currency: String,
    outstanding_minor: i64,
    credit_account_id: String,
}

struct SettlementSettings {
    chart_id: String,
    currency: String,
    cash_account_id: String,
}

/// Retained settlement validation order for the payable branch:
/// payment date, amount against the live outstanding balance,
/// then the Company settlement currency mapping.
fn validate_settlement(
    invoice: &SettlementInvoice,
    settings_currency: &str,
    payment_date: &str,
    amount_minor: i64,
) -> Result<()> {
    if payment_date < invoice.invoice_date.as_str() {
        return Err(invalid(
            "INVALID_PAYMENT_DATE",
            "Payment date cannot precede the invoice.",
        ));
    }
    if amount_minor <= 0 || amount_minor > invoice.outstanding_minor {
        return Err(invalid(
            "PAYMENT_EXCEEDS_BALANCE",
            "Amount must be positive and no greater than the outstanding balance.",
        ));
    }
    if invoice.currency != settings_currency {
        return Err(conflict(
            "CURRENCY_MAPPING_REQUIRED",
            "Configure settlement accounts for this invoice currency.",
        ));
    }
    Ok(())
}

/// Confirm one expense payment against its payable invoice.
/// Returns `(payment_id, new_outstanding_minor)`; the expense row
/// balance stays with the command core's settle write. Retained
/// order: invoice + settings + period resolve, settlement money,
/// settlement journal, payment, allocation, invoice balance.
pub async fn confirm_expense_payment(
    connection: &mut PgConnection,
    request: &ConfirmExpensePaymentRequest<'_>,
) -> Result<(String, i64)> {
    let company = CompanyId::new(request.company_id).map_err(|_| unavailable())?;
    let invoice = sqlx::query(
        "SELECT CAST(party_id AS text) party_id,kind,invoice_date::text invoice_date, \
         currency,outstanding_minor::bigint outstanding_minor, \
         CAST(credit_account_id AS text) credit_account_id \
         FROM finance_invoices WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(request.invoice_id)
    .bind(request.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let invoice = match invoice {
        Some(row) => SettlementInvoice {
            party_id: row.try_get("party_id").map_err(|_| unavailable())?,
            kind: row.try_get("kind").map_err(|_| unavailable())?,
            invoice_date: row.try_get("invoice_date").map_err(|_| unavailable())?,
            currency: row.try_get("currency").map_err(|_| unavailable())?,
            outstanding_minor: row
                .try_get("outstanding_minor")
                .map_err(|_| unavailable())?,
            credit_account_id: row
                .try_get("credit_account_id")
                .map_err(|_| unavailable())?,
        },
        None => {
            return Err(conflict(
                "EXPENSE_PAYABLE_REQUIRED",
                "The approved expense payable is unavailable.",
            ));
        }
    };
    if invoice.kind != "payable" {
        return Err(conflict(
            "EXPENSE_PAYABLE_REQUIRED",
            "The approved expense payable is unavailable.",
        ));
    }
    let settings = sqlx::query(
        "SELECT CAST(chart_id AS text) chart_id,currency, \
         CAST(cash_account_id AS text) cash_account_id \
         FROM commerce_settings WHERE company_id=$1 \
         ORDER BY currency LIMIT 1",
    )
    .bind(request.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let settings = match settings {
        Some(row) => SettlementSettings {
            chart_id: row.try_get("chart_id").map_err(|_| unavailable())?,
            currency: row.try_get("currency").map_err(|_| unavailable())?,
            cash_account_id: row.try_get("cash_account_id").map_err(|_| unavailable())?,
        },
        None => {
            return Err(conflict(
                "CURRENCY_MAPPING_REQUIRED",
                "Configure settlement accounts for this invoice currency.",
            ));
        }
    };
    validate_settlement(
        &invoice,
        &settings.currency,
        request.payment_date,
        request.amount_minor,
    )?;
    let period = sqlx::query_scalar::<_, String>(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' \
         AND start_date<=$2 AND end_date>=$2 ORDER BY start_date,id LIMIT 1",
    )
    .bind(request.company_id)
    .bind(request.payment_date)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(|| invalid("PERIOD_NOT_FOUND", "Accounting period not found."))?;
    require_expense_active(
        connection,
        request.company_id,
        request.expense_id,
        "EXPENSE_PAYMENT_CHANGED",
    )
    .await?;
    let payment_id = format!("payment-{}", request.command_id);
    lock_money(connection).await?;
    snapshot(
        connection,
        SnapshotArgs {
            company: &company,
            now: request.now,
            source_type: "finance_payment",
            source_id: &payment_id,
            amount_kind: "settled",
            transaction_date: request.payment_date,
            currency: &invoice.currency,
            amount_units: request.amount_minor,
            scale_pin: None,
        },
    )
    .await?;
    let journal_draft = JournalDraft {
        chart_id: settings.chart_id.clone(),
        period_id: period,
        entry_date: request.payment_date.to_owned(),
        currency: settings.currency.clone(),
        fx_rate: None,
        is_opening: false,
        memo: format!("Expense payment · {}", request.expense_id),
        source_type: "commerce_payment".to_owned(),
        source_id: Some(payment_id.clone()),
        lines: vec![
            JournalLineInput {
                account_id: invoice.credit_account_id.clone(),
                description: None,
                debit: minor_decimal(request.amount_minor)?,
                credit: "0".to_owned(),
                dimensions: None,
            },
            JournalLineInput {
                account_id: settings.cash_account_id.clone(),
                description: None,
                debit: "0".to_owned(),
                credit: minor_decimal(request.amount_minor)?,
                dimensions: None,
            },
        ],
    };
    let journal_id = persist_posted_journal(
        connection,
        PersistJournal {
            holding_id: request.holding_id,
            company_id: request.company_id,
            actor_user_id: request.actor_user_id,
            assignment_id: request.assignment_id,
            command_id: request.command_id,
            now: request.now,
            draft: journal_draft,
        },
    )
    .await?;
    snapshot(
        connection,
        SnapshotArgs {
            company: &company,
            now: request.now,
            source_type: "finance_journal",
            source_id: &journal_id,
            amount_kind: "debit_total",
            transaction_date: request.payment_date,
            currency: &invoice.currency,
            amount_units: request.amount_minor,
            scale_pin: None,
        },
    )
    .await?;
    exec_kind(
        connection,
        "commerce_payment_insert",
        vec![
            text(&payment_id),
            text(request.company_id),
            text(&invoice.party_id),
            text("payment"),
            text(&format!("PAY-{}", request.command_id)),
            text(request.payment_date),
            text(&settings.currency),
            Value::Number(request.amount_minor.into()),
            Value::Number(request.amount_minor.into()),
            text(&settings.cash_account_id),
            text(&journal_id),
            text(request.actor_user_id),
            text(request.actor_user_id),
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
            Value::Null,
        ],
    )
    .await?;
    exec_kind(
        connection,
        "commerce_allocation_insert",
        vec![
            text(&format!("allocation-{}", request.command_id)),
            text(request.company_id),
            text(&payment_id),
            text(request.invoice_id),
            Value::Number(request.amount_minor.into()),
            Value::Number(request.amount_minor.into()),
            Value::Number(request.amount_minor.into()),
            text(request.actor_user_id),
            Value::Number(request.now.into()),
        ],
    )
    .await?;
    exec_kind(
        connection,
        "commerce_invoice_outstanding",
        vec![
            Value::Number(request.amount_minor.into()),
            Value::Number(request.amount_minor.into()),
            Value::Number(request.amount_minor.into()),
            Value::Number(request.now.into()),
            text(request.invoice_id),
        ],
    )
    .await?;
    Ok((payment_id, invoice.outstanding_minor - request.amount_minor))
}

// ---------------------------------------------------------------------------
// Reverse: retained reversal journal/lines, reversal money,
// original journal reversed, payable invoice voided.
// ---------------------------------------------------------------------------

pub struct ReverseExpensePostingRequest<'a> {
    pub company_id: &'a str,
    pub expense_id: &'a str,
    pub invoice_id: &'a str,
    pub journal_id: &'a str,
    pub period_id: &'a str,
    pub entry_date: &'a str,
    pub total_minor: i64,
    pub reason: &'a str,
    pub command_id: &'a str,
    pub actor_id: &'a str,
    pub now: i64,
}

fn reversal_journal_id(command_id: &str) -> String {
    format!("expense-reversal-{command_id}")
}

/// Captured-original reversal money (retained
/// `snapshotMoneyReversal`): negated units at the original quote,
/// zero USD, original source linkage. Fresh path quotes a new
/// snapshot at `-total` after the two-decimal scale gate.
async fn reversal_money(
    connection: &mut PgConnection,
    company: &CompanyId,
    request: &ReverseExpensePostingRequest<'_>,
    reversal_id: &str,
) -> Result<()> {
    let captured = sqlx::query(
        "SELECT currency,currency_scale::bigint currency_scale, \
         amount_units::text amount_units,CAST(fx_rate_id AS text) fx_rate_id, \
         used_latest_fallback \
         FROM money_transaction_snapshots WHERE company_id=$1 \
         AND source_type='finance_journal' AND source_id=$2 \
         AND amount_kind='debit_total' LIMIT 1",
    )
    .bind(request.company_id)
    .bind(request.journal_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    match captured {
        Some(row) => {
            let original_units: i128 = row
                .try_get::<String, _>("amount_units")
                .map_err(|_| unavailable())?
                .parse()
                .map_err(|_| unavailable())?;
            if original_units <= 0 || i128::from(request.total_minor) > original_units {
                return Err(invalid(
                    "INVALID_REVERSAL_AMOUNT",
                    "The reversal exceeds the positive original money evidence.",
                ));
            }
            let rate_id: Option<String> = row
                .try_get::<Option<String>, _>("fx_rate_id")
                .map_err(|_| unavailable())?;
            exec_kind(
                connection,
                "money_snapshot_insert3",
                vec![
                    text(request.company_id),
                    text("finance_journal"),
                    text(reversal_id),
                    text("debit_total"),
                    text(request.entry_date),
                    text(
                        &row.try_get::<String, _>("currency")
                            .map_err(|_| unavailable())?,
                    ),
                    Value::Number(
                        row.try_get::<i64, _>("currency_scale")
                            .map_err(|_| unavailable())?
                            .into(),
                    ),
                    Value::Number((-request.total_minor).into()),
                    text("0"),
                    match rate_id {
                        Some(value) => text(&value),
                        None => Value::Null,
                    },
                    Value::Bool(
                        row.try_get::<bool, _>("used_latest_fallback")
                            .map_err(|_| unavailable())?,
                    ),
                    Value::Number(request.now.into()),
                    text("finance_journal"),
                    text(request.journal_id),
                    text("debit_total"),
                ],
            )
            .await?;
        }
        None => {
            let currency = sqlx::query_scalar::<_, String>(
                "SELECT currency FROM finance_journals WHERE id=$1",
            )
            .bind(request.journal_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(|| {
                conflict(
                    "EXPENSE_JOURNAL_INVALID",
                    "The expense posting is no longer available for reversal.",
                )
            })?;
            require_two_scale(connection, request.company_id, &currency).await?;
            snapshot(
                connection,
                SnapshotArgs {
                    company,
                    now: request.now,
                    source_type: "finance_journal",
                    source_id: reversal_id,
                    amount_kind: "debit_total",
                    transaction_date: request.entry_date,
                    currency: &currency,
                    amount_units: -request.total_minor,
                    scale_pin: None,
                },
            )
            .await?;
        }
    }
    Ok(())
}

/// Reverse one posted expense payable. Retained order: reversal
/// journal, reversal lines, reversal money, original journal
/// reversed, payable invoice voided. The open-period and
/// journal-posted guards mirror the TS staged guards at prep
/// fidelity (see REPORT.md). Returns the reversal journal id.
pub async fn reverse_expense_posting(
    connection: &mut PgConnection,
    request: &ReverseExpensePostingRequest<'_>,
) -> Result<String> {
    let company = CompanyId::new(request.company_id).map_err(|_| unavailable())?;
    let period_open = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE id=$1 \
         AND company_id=$2 AND state='open' AND start_date<=$3 AND end_date>=$3)",
    )
    .bind(request.period_id)
    .bind(request.company_id)
    .bind(request.entry_date)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if !period_open {
        return Err(conflict(
            "EXPENSE_CHANGED",
            "The expense posting changed. Reload to review the current version.",
        ));
    }
    let journal_posted = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM finance_journals \
         WHERE id=$1 AND status='posted')",
    )
    .bind(request.journal_id)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    if !journal_posted {
        return Err(conflict(
            "EXPENSE_CHANGED",
            "The expense posting changed. Reload to review the current version.",
        ));
    }
    require_expense_active(
        connection,
        request.company_id,
        request.expense_id,
        "EXPENSE_CHANGED",
    )
    .await?;
    let reversal_id = reversal_journal_id(request.command_id);
    exec_kind(
        connection,
        "expense_reversal_journal",
        vec![
            text(&reversal_id),
            text(request.period_id),
            text(&format!("REV-{}", request.command_id)),
            text(request.entry_date),
            text(request.expense_id),
            text(request.reason),
            text(request.actor_id),
            text(request.actor_id),
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
            text(request.journal_id),
        ],
    )
    .await?;
    exec_kind(
        connection,
        "expense_reversal_lines",
        vec![
            text(&reversal_id),
            text(&reversal_id),
            text(request.journal_id),
        ],
    )
    .await?;
    // Fence the money step: the captured branch writes its snapshot
    // row directly, the fresh branch quotes through `snapshot`.
    lock_money(connection).await?;
    reversal_money(connection, &company, request, &reversal_id).await?;
    exec_kind(
        connection,
        "expense_journal_reversed",
        vec![
            text(request.actor_id),
            Value::Number(request.now.into()),
            Value::Number(request.now.into()),
            text(request.journal_id),
        ],
    )
    .await?;
    exec_kind(
        connection,
        "expense_invoice_voided",
        vec![Value::Number(request.now.into()), text(request.invoice_id)],
    )
    .await?;
    Ok(reversal_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payable_number_is_the_retained_prefixed_digest() {
        let number = payable_invoice_number("expense-1");
        assert!(number.starts_with("EXP-"));
        assert_eq!(number.len(), 4 + 24);
        assert!(number[4..].bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(number, payable_invoice_number("expense-1"));
        assert_ne!(number, payable_invoice_number("expense-2"));
    }

    #[test]
    fn post_lines_carry_tax_only_when_taxed() {
        let untaxed = post_journal_lines("cat", "pay", "tax", 10_000, 0, 10_000).unwrap();
        assert_eq!(untaxed.len(), 2);
        assert_eq!(untaxed[0].debit, "100.00");
        assert_eq!(untaxed[1].credit, "100.00");
        let taxed = post_journal_lines("cat", "pay", "tax", 10_000, 700, 10_700).unwrap();
        assert_eq!(taxed.len(), 3);
        assert_eq!(taxed[2].account_id, "tax");
        assert_eq!(taxed[2].debit, "7.00");
    }

    #[test]
    fn expense_active_requires_present_uncancelled_row() {
        assert!(expense_active(Some(None)));
        assert!(!expense_active(Some(Some(1))));
        assert!(!expense_active(None));
    }

    #[test]
    fn posting_facts_rejects_cancelled_and_missing_expense() {
        let active = posting_facts(Some((
            None,
            "payment".to_owned(),
            Some("party-1".to_owned()),
        )))
        .unwrap();
        assert_eq!(active, ("payment".to_owned(), Some("party-1".to_owned())));
        assert_eq!(
            posting_facts(Some((
                Some(1),
                "payment".to_owned(),
                Some("party-1".to_owned()),
            )))
            .unwrap_err()
            .code,
            "EXPENSE_CHANGED"
        );
        assert_eq!(posting_facts(None).unwrap_err().code, "EXPENSE_CHANGED");
    }

    #[test]
    fn reversal_id_follows_the_retained_key_shape() {
        assert_eq!(reversal_journal_id("cmd-1"), "expense-reversal-cmd-1");
    }

    #[test]
    fn settlement_validation_keeps_retained_codes() {
        let invoice = SettlementInvoice {
            party_id: "p-1".to_owned(),
            kind: "payable".to_owned(),
            invoice_date: "2026-09-02".to_owned(),
            currency: "THB".to_owned(),
            outstanding_minor: 5_000,
            credit_account_id: "pay".to_owned(),
        };
        assert_eq!(
            validate_settlement(&invoice, "THB", "2026-09-01", 100)
                .unwrap_err()
                .code,
            "INVALID_PAYMENT_DATE"
        );
        assert_eq!(
            validate_settlement(&invoice, "THB", "2026-09-02", 5_001)
                .unwrap_err()
                .code,
            "PAYMENT_EXCEEDS_BALANCE"
        );
        assert_eq!(
            validate_settlement(&invoice, "USD", "2026-09-02", 100)
                .unwrap_err()
                .code,
            "CURRENCY_MAPPING_REQUIRED"
        );
        assert!(validate_settlement(&invoice, "THB", "2026-09-02", 5_000).is_ok());
    }
}
