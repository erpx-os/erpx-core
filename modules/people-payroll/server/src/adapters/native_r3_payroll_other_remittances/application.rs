//! Ports and orchestration for the other-liability remittance
//! writes (`remitPayrollOtherLiability`,
//! `importPayrollOtherLiabilityBankEvidence`,
//! `ignorePayrollOtherLiabilityBankEvidence`) and the statutory
//! remit (`remitPayrollLiability`). Owner Pg reads and
//! one-transaction staged commits (with retained-evidence proof
//! re-reads inside the unit transaction) live in `postgres`;
//! journal planning, money snapshot, bank import facts, the
//! production statutory fence and production module fences stay
//! composition ports.

use super::domain::{
    BankIgnoreInput, BankIgnoreResult, BankImportInput, BankImportPlan, BankImportPublic,
    FinanceState, JournalLine, JournalPlan, MoneyPlan, OP_BANK_IGNORE, OP_BANK_IMPORT,
    OP_REMIT_OTHER, OP_REMIT_STATUTORY, PostedRunRow, RemitActor, RemitOtherInput,
    RemitOtherResult, RemitStatutoryInput, RemitStatutoryResult, SourceImage,
    bank_command_input_json, bank_ignore_input_json, bank_stored_result, changed_bank,
    changed_remit, context_key, decimal_to_minor, liability_balances, minor_to_decimal,
    references_unchanged, remit_other_input_json, remit_statutory_input_json, require_permission,
    require_unit_scope, retained_evidence, statutory_description, text_field,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type RemitFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll source +
/// finance other-remittance / remittance read plans).
pub trait RemitReads: Send + Sync {
    fn other_source<'a>(
        &'a self,
        company_id: &'a str,
        run_id: &'a str,
    ) -> RemitFuture<'a, Option<SourceImage>>;
    fn schema_available<'a>(&'a self) -> RemitFuture<'a, bool>;
    fn finance_state<'a>(
        &'a self,
        company_id: &'a str,
        source: &'a SourceImage,
    ) -> RemitFuture<'a, Option<FinanceState>>;
    fn journal_image<'a>(
        &'a self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> RemitFuture<'a, Option<Value>>;
    fn money_image<'a>(
        &'a self,
        company_id: &'a str,
        remittance_id: &'a str,
    ) -> RemitFuture<'a, Option<Value>>;
    fn posted_run<'a>(
        &'a self,
        company_id: &'a str,
        run_id: &'a str,
    ) -> RemitFuture<'a, Option<PostedRunRow>>;
    fn statutory_credits<'a>(
        &'a self,
        journal_id: &'a str,
        description: &'a str,
    ) -> RemitFuture<'a, Vec<(String, i64)>>;
    fn statutory_remitted<'a>(&'a self, run_id: &'a str, kind: &'a str) -> RemitFuture<'a, i64>;
    fn remit_bank_tx<'a>(
        &'a self,
        company_id: &'a str,
        transaction_id: &'a str,
    ) -> RemitFuture<'a, Option<StatBankTxRow>>;
    fn remit_bank_account<'a>(
        &'a self,
        company_id: &'a str,
        bank_account_id: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> RemitFuture<'a, bool>;
    fn remit_periods<'a>(
        &'a self,
        company_id: &'a str,
        transaction_date: &'a str,
    ) -> RemitFuture<'a, Vec<String>>;
}

/// One statutory remit bank-transaction projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StatBankTxRow {
    pub id: String,
    pub version: i64,
    pub amount_minor: i64,
    pub currency: String,
    pub match_status: String,
    pub transaction_date: String,
    pub external_id: String,
    pub bank_account: String,
}

pub struct JournalReq<'a> {
    pub actor: &'a RemitActor,
    pub chart_id: &'a str,
    pub period_id: &'a str,
    pub entry_date: &'a str,
    pub currency: &'a str,
    pub memo: &'a str,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub lines: &'a [JournalLine],
    pub key: &'a str,
}

/// Finance journal port (`prepareJournal` planning).
pub trait JournalPort: Send + Sync {
    fn prepare<'a>(&'a self, req: &'a JournalReq<'a>) -> RemitFuture<'a, JournalPlan>;
}

pub struct MoneyReq<'a> {
    pub actor: &'a RemitActor,
    pub source_type: &'a str,
    pub source_id: &'a str,
    pub amount_kind: &'a str,
    pub transaction_date: &'a str,
    pub currency: &'a str,
    pub currency_scale: i64,
    pub amount_units: &'a str,
}

/// Money snapshot port (`snapshotMoney` planning).
pub trait MoneyPort: Send + Sync {
    fn snapshot<'a>(&'a self, req: &'a MoneyReq<'a>) -> RemitFuture<'a, MoneyPlan>;
}

/// Finance bank-import port (statement/movement facts + steps
/// for the owned-unit commit).
pub trait BankPort: Send + Sync {
    fn prepare_import<'a>(
        &'a self,
        actor: &'a RemitActor,
        input: &'a BankImportInput,
        key: &'a str,
        now_ms: i64,
    ) -> RemitFuture<'a, BankImportPlan>;
}

/// Production statutory fence (environment gate owned by impl).
pub trait StatutoryPort: Send + Sync {
    fn assert_ready<'a>(&'a self, actor: &'a RemitActor, run_id: &'a str) -> RemitFuture<'a, ()>;
}

/// Production module fence (environment gate owned by impl).
pub trait ModulePort: Send + Sync {
    fn assert_enabled<'a>(&'a self, actor: &'a RemitActor, module: &'a str) -> RemitFuture<'a, ()>;
}

fn port_unavailable(what: &str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_OTHER_REMITTANCE_PORT_UNAVAILABLE",
        match what {
            "journal" => "The native remittance journal planner is unavailable.",
            "money" => "The native remittance money snapshot is unavailable.",
            "bank" => "The native remittance bank import is unavailable.",
            "statutory" => "The native remittance statutory fence is unavailable.",
            _ => "The native remittance module fence is unavailable.",
        },
    )
}

pub struct FailClosedJournal;
impl JournalPort for FailClosedJournal {
    fn prepare<'a>(&'a self, _req: &'a JournalReq<'a>) -> RemitFuture<'a, JournalPlan> {
        Box::pin(async move { Err(port_unavailable("journal")) })
    }
}

pub struct FailClosedMoney;
impl MoneyPort for FailClosedMoney {
    fn snapshot<'a>(&'a self, _req: &'a MoneyReq<'a>) -> RemitFuture<'a, MoneyPlan> {
        Box::pin(async move { Err(port_unavailable("money")) })
    }
}

pub struct FailClosedBank;
impl BankPort for FailClosedBank {
    fn prepare_import<'a>(
        &'a self,
        _a: &'a RemitActor,
        _i: &'a BankImportInput,
        _k: &'a str,
        _n: i64,
    ) -> RemitFuture<'a, BankImportPlan> {
        Box::pin(async move { Err(port_unavailable("bank")) })
    }
}

pub struct FailClosedStatutory;
impl StatutoryPort for FailClosedStatutory {
    fn assert_ready<'a>(&'a self, _a: &'a RemitActor, _r: &'a str) -> RemitFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable("statutory")) })
    }
}

pub struct FailClosedModule;
impl ModulePort for FailClosedModule {
    fn assert_enabled<'a>(&'a self, _a: &'a RemitActor, _m: &'a str) -> RemitFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable("module")) })
    }
}

pub struct CommitOther<'a> {
    pub actor: &'a RemitActor,
    pub input: &'a RemitOtherInput,
    pub source: &'a SourceImage,
    pub before: &'a FinanceState,
    pub journal: &'a JournalPlan,
    pub money: &'a MoneyPlan,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct CommitImport<'a> {
    pub actor: &'a RemitActor,
    pub input: &'a BankImportInput,
    pub source: &'a SourceImage,
    pub before: &'a FinanceState,
    pub plan: &'a BankImportPlan,
    pub stored_result: &'a Value,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct CommitIgnore<'a> {
    pub actor: &'a RemitActor,
    pub input: &'a BankIgnoreInput,
    pub source: &'a SourceImage,
    pub before: &'a FinanceState,
    pub import_key: &'a str,
    pub stored_result_json: &'a str,
    pub key: &'a str,
    pub now_ms: i64,
}

pub struct CommitStatutory<'a> {
    pub actor: &'a RemitActor,
    pub input: &'a RemitStatutoryInput,
    pub run: &'a PostedRunRow,
    pub due_account_id: &'a str,
    pub remittance_id: &'a str,
    pub journal: &'a JournalPlan,
    pub remaining_minor: i64,
    pub key: &'a str,
    pub now_ms: i64,
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgOtherRemittances`.
pub trait RemitUnit: Send + Sync {
    fn replay_remit_other<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<RemitOtherResult>>;
    fn replay_bank_import<'a>(&'a self, key: &'a str, hash: &str)
    -> RemitFuture<'a, Option<Value>>;
    fn replay_bank_ignore<'a>(&'a self, key: &'a str, hash: &str)
    -> RemitFuture<'a, Option<Value>>;
    fn replay_remit_statutory<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<RemitStatutoryResult>>;
    fn commit_remit_other<'a>(
        &'a self,
        req: &'a CommitOther<'a>,
    ) -> RemitFuture<'a, RemitOtherResult>;
    fn commit_bank_import<'a>(
        &'a self,
        req: &'a CommitImport<'a>,
    ) -> RemitFuture<'a, BankImportPublic>;
    fn commit_bank_ignore<'a>(
        &'a self,
        req: &'a CommitIgnore<'a>,
    ) -> RemitFuture<'a, BankIgnoreResult>;
    fn commit_remit_statutory<'a>(
        &'a self,
        req: &'a CommitStatutory<'a>,
    ) -> RemitFuture<'a, RemitStatutoryResult>;
}

pub struct RemitPorts {
    pub reads: Arc<dyn RemitReads>,
    pub journal: Arc<dyn JournalPort>,
    pub money: Arc<dyn MoneyPort>,
    pub bank: Arc<dyn BankPort>,
    pub statutory: Arc<dyn StatutoryPort>,
    pub module: Arc<dyn ModulePort>,
    pub unit: Arc<dyn RemitUnit>,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn key_invalid() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn posting_missing() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_POSTING_MISSING",
        "Use the original independently approved and posted Payroll accrual.",
    )
}

fn schema_missing() -> BusinessError {
    err(
        FailureKind::Unavailable,
        "PAYROLL_REMITTANCE_SCHEMA_REQUIRED",
        "Install the reviewed Payroll other-liability schema before recording new settlement.",
    )
}

/// Retained unit open: permissions, scope, module fences, source.
async fn open_unit(
    ports: &RemitPorts,
    actor: &RemitActor,
    run_id: &str,
    write_bank: bool,
) -> Result<SourceImage, BusinessError> {
    require_permission(actor, "finance.pay")?;
    if write_bank {
        require_permission(actor, "finance.write")?;
    }
    require_unit_scope(actor)?;
    ports.module.assert_enabled(actor, "people_payroll").await?;
    ports.module.assert_enabled(actor, "finance").await?;
    ports
        .reads
        .other_source(&actor.company_id, run_id)
        .await?
        .ok_or_else(posting_missing)
}

async fn state_or_missing(
    ports: &RemitPorts,
    actor: &RemitActor,
    source: &SourceImage,
) -> Result<FinanceState, BusinessError> {
    ports
        .reads
        .finance_state(&actor.company_id, source)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::Conflict,
                "PAYROLL_POSTING_MISSING",
                "Use the original posted Payroll accrual journal.",
            )
        })
}

fn find_bank_account<'a>(state: &'a FinanceState, account_id: &str) -> Option<&'a Value> {
    state
        .references
        .accounts
        .iter()
        .find(|row| text_field(row, "id") == account_id)
}

fn bank_account_invalid(message: &'static str) -> BusinessError {
    err(FailureKind::InvalidInput, "BANK_ACCOUNT_INVALID", message)
}

/// Retained remit order: unit open, schema probe, replay (+
/// retained recheck), state/context, statutory fence, prepare
/// (balance/evidence/bank/period/journal/money), staged commit.
pub async fn remit_other(
    ports: &RemitPorts,
    actor: &RemitActor,
    run_id: &str,
    input: &RemitOtherInput,
    key: &str,
    now_ms: i64,
) -> Result<RemitOtherResult, BusinessError> {
    let source = open_unit(ports, actor, run_id, false).await?;
    if !ports.reads.schema_available().await? {
        return Err(schema_missing());
    }
    let remittance_id = format!("payroll-remit-{key}");
    let hash = super::domain::request_hash(
        actor,
        OP_REMIT_OTHER,
        run_id,
        &remit_other_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_remit_other(key, &hash).await? {
        if prior.id != remittance_id
            || prior.run_id != run_id
            || prior.kind != input.kind
            || prior.liability_account_id != input.liability_account_id
            || prior.amount_minor != input.amount_minor
        {
            return Err(changed_remit());
        }
        retain_remit_row(ports, actor, &source, input, &prior).await?;
        return Ok(prior);
    }
    let state = state_or_missing(ports, actor, &source).await?;
    let expected_context = context_key(actor, &source, &state);
    if input.expected_run_version != source.run_version() || input.context_key != expected_context {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_REMITTANCE_CONTEXT_CHANGED",
            "Refresh the current Payroll account and source evidence before settlement.",
        ));
    }
    ports.statutory.assert_ready(actor, run_id).await?;
    let balances = liability_balances(&state)?;
    let due = balances
        .iter()
        .find(|row| row.kind == input.kind && row.account_id == input.liability_account_id)
        .ok_or_else(|| {
            err(
                FailureKind::InvalidInput,
                "PAYROLL_LIABILITY_EXCEEDED",
                "Remit no more than this actual per-account Payroll liability.",
            )
        })?;
    if input.amount_minor > due.outstanding_minor {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_LIABILITY_EXCEEDED",
            "Remit no more than this actual per-account Payroll liability.",
        ));
    }
    let retained = retained_evidence(&state, &source, false)?;
    let evidence = retained
        .iter()
        .find(|row| text_field(&row.movement, "id") == input.bank_transaction_id)
        .ok_or_else(|| {
            err(
                FailureKind::InvalidInput,
                "BANK_EVIDENCE_MISMATCH",
                "Use the exact retained Payroll-source bank debit, account, currency, date, reference and version.",
            )
        })?;
    let date = text_field(&evidence.movement, "transaction_date");
    let evidence_ok = text_field(&evidence.marker, "kind") == input.kind
        && text_field(&evidence.marker, "liabilityAccountId") == input.liability_account_id
        && super::domain::num_field(&evidence.movement, "version") == input.bank_version
        && matches!(
            text_field(&evidence.movement, "match_status").as_str(),
            "unmatched" | "proposed"
        )
        && text_field(&evidence.statement, "bank_account") == input.bank_account_id
        && text_field(&evidence.movement, "currency") == source.run_currency()
        && super::domain::num_field(&evidence.movement, "amount_minor") == -input.amount_minor
        && text_field(&evidence.movement, "external_id") == input.bank_reference
        && date >= source.run_period_end();
    if !evidence_ok {
        return Err(err(
            FailureKind::InvalidInput,
            "BANK_EVIDENCE_MISMATCH",
            "Use the exact retained Payroll-source bank debit, account, currency, date, reference and version.",
        ));
    }
    let bank = find_bank_account(&state, &input.bank_account_id);
    let bank_ok = bank.is_some_and(|row| {
        text_field(row, "status") == "active"
            && text_field(row, "category") == "asset"
            && text_field(row, "currency") == source.run_currency()
            && text_field(row, "control_kind") == "bank"
    });
    if !bank_ok {
        return Err(bank_account_invalid(
            "Use an active bank asset account in the original Payroll chart and currency.",
        ));
    }
    let periods: Vec<&Value> = state
        .references
        .periods
        .iter()
        .filter(|row| {
            text_field(row, "state") == "open"
                && text_field(row, "start_date") <= date
                && text_field(row, "end_date") >= date
        })
        .collect();
    if periods.len() != 1 {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_SETTLEMENT_PERIOD_REQUIRED",
            "One open accounting period must contain this bank debit date.",
        ));
    }
    let chart_id = text_field(&state.header, "chart_id");
    let period_id = text_field(periods[0], "id");
    let lines = vec![
        JournalLine {
            account_id: input.liability_account_id.clone(),
            debit: minor_to_decimal(input.amount_minor),
            credit: "0".to_owned(),
            description: "Original nonstatutory Payroll liability remitted".to_owned(),
        },
        JournalLine {
            account_id: input.bank_account_id.clone(),
            debit: "0".to_owned(),
            credit: minor_to_decimal(input.amount_minor),
            description: "Confirmed source-bound Payroll bank debit".to_owned(),
        },
    ];
    let journal_key = format!("{key}-journal");
    let journal = ports
        .journal
        .prepare(&JournalReq {
            actor,
            chart_id: &chart_id,
            period_id: &period_id,
            entry_date: &date,
            currency: &source.run_currency(),
            memo: &input.reason,
            source_type: "payroll_remittance",
            source_id: &remittance_id,
            lines: &lines,
            key: &journal_key,
        })
        .await?;
    let money = ports
        .money
        .snapshot(&MoneyReq {
            actor,
            source_type: "payroll_other_remittance",
            source_id: &remittance_id,
            amount_kind: "paid",
            transaction_date: &date,
            currency: &source.run_currency(),
            currency_scale: 2,
            amount_units: &input.amount_minor.to_string(),
        })
        .await?;
    ports
        .unit
        .commit_remit_other(&CommitOther {
            actor,
            input,
            source: &source,
            before: &state,
            journal: &journal,
            money: &money,
            key,
            now_ms,
        })
        .await
}

/// Retained no-plan retain recheck for a replayed remit.
async fn retain_remit_row(
    ports: &RemitPorts,
    actor: &RemitActor,
    source: &SourceImage,
    input: &RemitOtherInput,
    prior: &RemitOtherResult,
) -> Result<(), BusinessError> {
    let state = state_or_missing(ports, actor, source).await?;
    let row = state
        .remittances
        .iter()
        .find(|row| text_field(row, "id") == prior.id)
        .ok_or_else(changed_remit)?;
    let retained = retained_evidence(&state, source, false)?;
    let evidence = retained
        .iter()
        .find(|row| text_field(&row.movement, "id") == input.bank_transaction_id)
        .ok_or_else(changed_remit)?;
    let journal_id = text_field(row, "journal_id");
    let journal = ports
        .reads
        .journal_image(&actor.company_id, &journal_id)
        .await?;
    let money = ports
        .reads
        .money_image(&actor.company_id, &prior.id)
        .await?;
    let ok = text_field(row, "run_id") == source.run_id()
        && text_field(row, "company_id") == actor.company_id
        && text_field(row, "kind") == input.kind
        && text_field(row, "liability_account_id") == input.liability_account_id
        && super::domain::num_field(row, "amount_minor") == input.amount_minor
        && text_field(row, "bank_account_id") == input.bank_account_id
        && text_field(row, "bank_transaction_id") == input.bank_transaction_id
        && text_field(row, "bank_reference") == input.bank_reference
        && text_field(row, "recorded_by") == actor.user_id
        && text_field(row, "reason") == input.reason
        && text_field(&evidence.movement, "match_status") == "matched"
        && text_field(&evidence.movement, "matched_type") == "payroll_remittance"
        && text_field(&evidence.movement, "matched_id") == prior.id
        && journal.is_some()
        && money.is_some();
    if !ok {
        return Err(changed_remit());
    }
    Ok(())
}

/// Retained bank-import order: unit open (finance.pay+write),
/// schema probe, state/context, replay or (gates + bank port +
/// stored result), commit with in-tx proof (fresh) or pool proof
/// (prior).
pub async fn import_bank_evidence(
    ports: &RemitPorts,
    actor: &RemitActor,
    run_id: &str,
    input: &BankImportInput,
    key: &str,
    now_ms: i64,
) -> Result<BankImportPublic, BusinessError> {
    let source = open_unit(ports, actor, run_id, true).await?;
    if !ports.reads.schema_available().await? {
        return Err(schema_missing());
    }
    let before = state_or_missing(ports, actor, &source).await?;
    let expected_context = context_key(actor, &source, &before);
    let command_json = bank_command_input_json(input, run_id, &source.identity);
    let hash = super::domain::request_hash(
        actor,
        OP_BANK_IMPORT,
        &format!("statement-{key}"),
        &command_json,
    );
    if let Some(prior) = ports.unit.replay_bank_import(key, &hash).await? {
        let after = state_or_missing(ports, actor, &source).await?;
        let retained = retained_evidence(&after, &source, true)?;
        let proof = retained
            .iter()
            .find(|row| row.key == key)
            .ok_or_else(changed_bank)?;
        let ok = text_field(&prior, "id") == format!("statement-{key}")
            && text_field(&prior, "status") == "imported"
            && super::domain::num_field(&prior, "imported") == 1
            && text_field(&prior, "payrollRunId") == run_id
            && text_field(&prior, "kind") == input.kind
            && text_field(&prior, "liabilityAccountId") == input.liability_account_id
            && text_field(&prior, "bankTransactionId") == format!("bankrow-{key}-0")
            && references_unchanged(&before, &after, None)
            && before.remittances_json() == after.remittances_json()
            && before.evidence_json() == after.evidence_json();
        let _ = proof;
        if !ok {
            return Err(changed_bank());
        }
        return Ok(BankImportPublic {
            id: text_field(&prior, "id"),
            status: "imported".to_owned(),
            imported: 1,
            payroll_run_id: run_id.to_owned(),
            kind: input.kind.clone(),
            liability_account_id: input.liability_account_id.clone(),
            bank_transaction_id: text_field(&prior, "bankTransactionId"),
        });
    }
    if input.expected_run_version != source.run_version() || input.context_key != expected_context {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_REMITTANCE_CONTEXT_CHANGED",
            "Refresh the actual Payroll liability before importing its bank observation.",
        ));
    }
    let balances = liability_balances(&before)?;
    let due = balances
        .iter()
        .find(|row| row.kind == input.kind && row.account_id == input.liability_account_id);
    let amount = decimal_to_minor(&input.row.amount);
    let retained_before = retained_evidence(&before, &source, true)?;
    let imported: i64 = retained_before
        .iter()
        .filter(|row| {
            text_field(&row.marker, "kind") == input.kind
                && text_field(&row.marker, "liabilityAccountId") == input.liability_account_id
                && row.ignored.is_none()
        })
        .map(|row| -super::domain::num_field(&row.movement, "amount_minor"))
        .sum();
    let row_ok = match (due, amount) {
        (Some(due), Some(amount)) => {
            amount < 0
                && -amount <= due.outstanding_minor
                && imported - amount <= due.accrued_minor
                && input.row.currency.to_uppercase() == source.run_currency()
                && input.row.transaction_date >= source.run_period_end()
                && input.row.transaction_date <= input.statement_date
        }
        _ => false,
    };
    if !row_ok {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_BANK_EVIDENCE_MISMATCH",
            "Use this exact accrued account, current remaining amount, currency and bank debit date.",
        ));
    }
    let bank = find_bank_account(&before, &input.bank_account);
    let bank_ok = bank.is_some_and(|row| {
        text_field(row, "status") == "active"
            && text_field(row, "category") == "asset"
            && text_field(row, "control_kind") == "bank"
            && text_field(row, "currency") == source.run_currency()
    });
    if !bank_ok {
        return Err(bank_account_invalid(
            "Select the active bank asset account in this original Payroll chart and currency.",
        ));
    }
    let plan = ports.bank.prepare_import(actor, input, key, now_ms).await?;
    let stored = bank_stored_result(actor, input, &plan, run_id, &source, key, now_ms);
    ports
        .unit
        .commit_bank_import(&CommitImport {
            actor,
            input,
            source: &source,
            before: &before,
            plan: &plan,
            stored_result: &stored,
            key,
            now_ms,
        })
        .await
}

/// Retained bank-ignore order: unit open (finance.pay+write),
/// schema probe, state/context, replay or (evidence gate + stored
/// result), commit with in-tx proof (fresh) or pool proof (prior).
pub async fn ignore_bank_evidence(
    ports: &RemitPorts,
    actor: &RemitActor,
    run_id: &str,
    input: &BankIgnoreInput,
    key: &str,
    now_ms: i64,
) -> Result<BankIgnoreResult, BusinessError> {
    let source = open_unit(ports, actor, run_id, true).await?;
    if !ports.reads.schema_available().await? {
        return Err(schema_missing());
    }
    let before = state_or_missing(ports, actor, &source).await?;
    let expected_context = context_key(actor, &source, &before);
    let hash = super::domain::request_hash(
        actor,
        OP_BANK_IGNORE,
        &input.bank_transaction_id,
        &bank_ignore_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_bank_ignore(key, &hash).await? {
        let after = state_or_missing(ports, actor, &source).await?;
        if before.canonical() != after.canonical() {
            return Err(changed_bank());
        }
        return Ok(BankIgnoreResult {
            id: text_field(&prior, "id"),
            status: "ignored".to_owned(),
            version: input.bank_version + 1,
            payroll_run_id: run_id.to_owned(),
            kind: input.kind.clone(),
            liability_account_id: input.liability_account_id.clone(),
        });
    }
    if input.expected_run_version != source.run_version() || input.context_key != expected_context {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_REMITTANCE_CONTEXT_CHANGED",
            "Refresh this original Payroll bank observation before ignoring it.",
        ));
    }
    let retained = retained_evidence(&before, &source, true)?;
    let evidence = retained
        .iter()
        .find(|row| text_field(&row.movement, "id") == input.bank_transaction_id)
        .ok_or_else(|| {
            err(
                FailureKind::InvalidInput,
                "PAYROLL_BANK_EVIDENCE_MISMATCH",
                "Only this exact unused Payroll bank observation can be ignored.",
            )
        })?;
    let gate_ok = text_field(&evidence.marker, "kind") == input.kind
        && text_field(&evidence.marker, "liabilityAccountId") == input.liability_account_id
        && super::domain::num_field(&evidence.movement, "version") == input.bank_version
        && matches!(
            text_field(&evidence.movement, "match_status").as_str(),
            "unmatched" | "proposed"
        )
        && evidence.ignored.is_none();
    if !gate_ok {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_BANK_EVIDENCE_MISMATCH",
            "Only this exact unused Payroll bank observation can be ignored.",
        ));
    }
    let import_key = evidence.key.clone();
    let stored = super::domain::bank_ignore_stored(actor, input, run_id, &source, &import_key, key);
    let stored_json = serde_json::to_string(&stored).map_err(|_| {
        err(
            FailureKind::Unavailable,
            "PEOPLE_PAYROLL_OTHER_REMITTANCES_UNAVAILABLE",
            "The native People Payroll remittance service is unavailable.",
        )
    })?;
    ports
        .unit
        .commit_bank_ignore(&CommitIgnore {
            actor,
            input,
            source: &source,
            before: &before,
            import_key: &import_key,
            stored_result_json: &stored_json,
            key,
            now_ms,
        })
        .await
}

/// Retained statutory remit order: authorize + scope, replay,
/// posted run, statutory fence, version, obligation, bank
/// evidence/account/period gates, journal, staged commit.
pub async fn remit_statutory(
    ports: &RemitPorts,
    actor: &RemitActor,
    run_id: &str,
    input: &RemitStatutoryInput,
    key: &str,
    now_ms: i64,
) -> Result<RemitStatutoryResult, BusinessError> {
    require_permission(actor, "finance.pay")?;
    if !actor.has_company_scope() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Use a company Treasury assignment to remit payroll liabilities.",
        ));
    }
    let hash = super::domain::request_hash(
        actor,
        OP_REMIT_STATUTORY,
        run_id,
        &remit_statutory_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_remit_statutory(key, &hash).await? {
        return Ok(prior);
    }
    let run = ports
        .reads
        .posted_run(&actor.company_id, run_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::Conflict,
                "PAYROLL_POSTING_MISSING",
                "A posted payroll accrual is required before remitting statutory liabilities.",
            )
        })?;
    ports.statutory.assert_ready(actor, run_id).await?;
    if run.version != input.expected_run_version {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_RUN_CHANGED",
            "Refresh the payroll run before remitting its liability.",
        ));
    }
    let description = statutory_description(&input.kind);
    let credits = ports
        .reads
        .statutory_credits(&run.journal_id, description)
        .await?;
    if credits.len() > 1 || credits.iter().any(|(_, amount)| *amount < 0) {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_LIABILITY_AMBIGUOUS",
            "The statutory liability must have one account and a nonnegative posted balance.",
        ));
    }
    let accrued = credits.first().map(|(_, amount)| *amount).unwrap_or(0);
    let remitted = ports.reads.statutory_remitted(run_id, &input.kind).await?;
    let outstanding = accrued - remitted;
    if outstanding < 0 {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_LIABILITY_INVALID",
            "Statutory liability totals need Finance review.",
        ));
    }
    let due_account = credits.first().map(|(account, _)| account.clone());
    if due_account.is_none() || input.amount_minor > outstanding {
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_LIABILITY_EXCEEDED",
            "Remittance must not exceed the outstanding statutory liability.",
        ));
    }
    let due_account_id = due_account.unwrap_or_default();
    let transaction = ports
        .reads
        .remit_bank_tx(&actor.company_id, &input.bank_transaction_id)
        .await?;
    let tx_ok = transaction.as_ref().is_some_and(|tx| {
        tx.version == input.bank_version
            && matches!(tx.match_status.as_str(), "unmatched" | "proposed")
            && tx.bank_account == input.bank_account_id
            && tx.currency == run.currency
            && tx.amount_minor == -input.amount_minor
            && tx.external_id == input.bank_reference
            && tx.transaction_date >= run.period_end
    });
    let Some(transaction) = transaction.filter(|_| tx_ok) else {
        return Err(err(
            FailureKind::InvalidInput,
            "BANK_EVIDENCE_MISMATCH",
            "Match the exact imported bank debit, account, currency, date, reference and version.",
        ));
    };
    if !ports
        .reads
        .remit_bank_account(
            &actor.company_id,
            &input.bank_account_id,
            &run.chart_id,
            &run.currency,
        )
        .await?
    {
        return Err(bank_account_invalid(
            "Select an active bank asset account in this payroll chart and currency.",
        ));
    }
    let periods = ports
        .reads
        .remit_periods(&actor.company_id, &transaction.transaction_date)
        .await?;
    if periods.len() != 1 {
        return Err(err(
            FailureKind::Conflict,
            "PAYROLL_SETTLEMENT_PERIOD_REQUIRED",
            "One open accounting period must contain the bank transaction date.",
        ));
    }
    let remittance_id = format!("payroll-remit-{key}");
    let kind_words = input.kind.replace('_', " ");
    let memo = format!("Payroll {kind_words} remittance · {}", input.bank_reference);
    let lines = vec![
        JournalLine {
            account_id: due_account_id.clone(),
            debit: minor_to_decimal(input.amount_minor),
            credit: "0".to_owned(),
            description: "Statutory payroll payable remitted".to_owned(),
        },
        JournalLine {
            account_id: input.bank_account_id.clone(),
            debit: "0".to_owned(),
            credit: minor_to_decimal(input.amount_minor),
            description: "Confirmed statutory bank debit".to_owned(),
        },
    ];
    let journal_key = format!("{key}-journal");
    let journal = ports
        .journal
        .prepare(&JournalReq {
            actor,
            chart_id: &run.chart_id,
            period_id: &periods[0],
            entry_date: &transaction.transaction_date,
            currency: &run.currency,
            memo: &memo,
            source_type: "payroll_remittance",
            source_id: &remittance_id,
            lines: &lines,
            key: &journal_key,
        })
        .await?;
    ports
        .unit
        .commit_remit_statutory(&CommitStatutory {
            actor,
            input,
            run: &run,
            due_account_id: &due_account_id,
            remittance_id: &remittance_id,
            journal: &journal,
            remaining_minor: outstanding - input.amount_minor,
            key,
            now_ms,
        })
        .await
}
