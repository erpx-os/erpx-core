use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{
    command_key as wire_command_key, cursor_suffix, error_code, error_message, escape,
    valid_command_key,
};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invoice {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub id: String,
    pub number: String,
    pub memo: String,
    pub total_minor: i64,
    pub currency: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoicePage {
    pub items: Vec<Invoice>,
    pub next_cursor: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalPage {
    pub items: Vec<Journal>,
    pub next_cursor: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub read: bool,
    pub write: bool,
    pub approve: bool,
    pub pay: bool,
    pub role: Option<String>,
}

impl Access {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn can_write(&self) -> bool {
        self.write
    }

    pub fn can_approve(&self) -> bool {
        self.approve
    }

    pub fn can_pay(&self) -> bool {
        self.write && self.pay
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalLine {
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalDetail {
    pub journal: Journal,
    pub lines: Vec<JournalLine>,
    pub debit_total: i64,
    pub credit_total: i64,
    pub version: Option<i64>,
    pub chart_id: Option<String>,
    pub period_id: Option<String>,
    pub entry_date: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub is_opening: Option<bool>,
    pub fx_rate_micros: Option<i64>,
    pub access: Access,
}

impl JournalDetail {
    pub fn balanced(&self) -> bool {
        !self.lines.is_empty() && self.debit_total == self.credit_total
    }

    pub fn gap_minor(&self) -> i64 {
        (self.debit_total - self.credit_total).abs()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvoiceDetail {
    pub invoice: Invoice,
    pub version: i64,
    pub kind: String,
    pub source_type: String,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Voided {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartRef {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodRef {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRef {
    pub id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalLineDraft {
    pub account_id: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalDraftInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub fx_rate: Option<String>,
    pub memo: String,
    pub lines: Vec<JournalLineDraft>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedJournal {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditedJournal {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedJournal {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedJournal {
    pub reversal_journal_id: String,
    pub reversed_journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankTransaction {
    pub id: String,
    pub external_id: String,
    pub description: String,
    pub transaction_date: String,
    pub amount_minor: i64,
    pub currency: String,
    pub match_status: String,
    pub matched_type: Option<String>,
    pub matched_id: Option<String>,
    pub version: i64,
    pub bank_account: String,
    pub statement_number: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankPage {
    pub items: Vec<BankTransaction>,
    pub next_cursor: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCandidate {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub status: String,
    pub payment_date: String,
    pub amount_minor: i64,
    pub withheld_minor: i64,
    pub currency: String,
    pub bank_account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatch {
    pub selected: BankTransaction,
    pub payments: Vec<PaymentCandidate>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconciled {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub matched_type: String,
    pub matched_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refund {
    pub id: String,
    pub number: String,
    pub counterparty: String,
    pub amount_minor: i64,
    pub outstanding_minor: i64,
    pub currency: String,
    pub status: String,
    pub direction: String,
    pub version: i64,
    pub beneficiary_name: Option<String>,
    pub beneficiary_account: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundPage {
    pub items: Vec<Refund>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundInstruction {
    pub id: String,
    pub amount_minor: i64,
    pub planned_date: String,
    pub bank_account: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundDetail {
    pub refund: Refund,
    pub instructions: Vec<RefundInstruction>,
    pub can_approve: bool,
    pub can_pay: bool,
    pub can_review_exception: bool,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedRefund {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundAccountRef {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundPayoutContext {
    pub refund_id: String,
    pub status: String,
    pub version: i64,
    pub outstanding_minor: i64,
    pub currency: String,
    pub return_date: Option<String>,
    pub can_pay: bool,
    pub accounts: Vec<RefundAccountRef>,
    pub fx_accounts: Vec<RefundAccountRef>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundInstructionInput {
    pub expected_version: i64,
    pub amount: String,
    pub planned_date: String,
    pub cash_account_id: String,
    pub fx_gain_account_id: Option<String>,
    pub fx_loss_account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRefundInstruction {
    pub id: String,
    pub obligation_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundExportItem {
    pub id: String,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundExport {
    pub id: String,
    pub format: String,
    pub content: String,
    pub sha256: String,
    pub rows: i64,
    pub confirmation_required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedRefund {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub payment_id: String,
    pub journal_id: String,
    pub fx_journal_id: Option<String>,
    pub base_carrying_minor: i64,
    pub cash_base_minor: i64,
    pub realized_fx_minor: i64,
    pub bank_transaction_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptedRefund {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundConfirmContext {
    pub refund_id: String,
    pub bank: Vec<BankTransaction>,
    pub periods: Vec<BookPeriod>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payment {
    pub id: String,
    pub number: String,
    pub kind: String,
    pub counterparty: String,
    pub payment_date: String,
    pub amount_minor: i64,
    pub outstanding_minor: i64,
    pub currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentPage {
    pub items: Vec<Payment>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentAllocation {
    pub id: String,
    pub invoice_id: String,
    pub invoice_number: String,
    pub status: String,
    pub amount_minor: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentDetail {
    pub payment: Payment,
    pub withheld_minor: i64,
    pub bank_account: Option<String>,
    pub journal_id: Option<String>,
    pub party_id: Option<String>,
    pub party_code: Option<String>,
    pub settlement_invoice_id: Option<String>,
    pub version: i64,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub released_by: Option<String>,
    pub allocations: Vec<PaymentAllocation>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedPayment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub bank_evidence_required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRule {
    pub id: String,
    pub primary_chart_id: String,
    pub secondary_chart_id: String,
    pub primary_name: String,
    pub secondary_name: String,
    pub effective_date: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookMapping {
    pub rule_id: String,
    pub primary_account_id: String,
    pub secondary_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionDefinition {
    pub id: String,
    pub code: String,
    pub name: String,
    pub required: bool,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionValue {
    pub id: String,
    pub dimension_id: String,
    pub code: String,
    pub name: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionValueInput {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DimensionCreateInput {
    pub code: String,
    pub name: String,
    pub required: bool,
    pub values: Vec<DimensionValueInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedDimension {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookWorkspace {
    pub rules: Vec<BookRule>,
    pub mappings: Vec<BookMapping>,
    pub definitions: Vec<DimensionDefinition>,
    pub values: Vec<DimensionValue>,
    pub charts: Vec<BookChart>,
    pub accounts: Vec<BookAccount>,
    pub periods: Vec<BookPeriod>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRuleMappingInput {
    pub primary_account_id: String,
    pub secondary_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookRulePrepareInput {
    pub primary_chart_id: String,
    pub secondary_chart_id: String,
    pub effective_date: String,
    pub opening_period_id: String,
    pub reason: String,
    pub mappings: Vec<BookRuleMappingInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookOpeningRow {
    pub account_id: String,
    pub dimensions: String,
    pub minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookRule {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub opening_hash: String,
    pub opening: Vec<BookOpeningRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBookRule {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraft {
    pub id: String,
    pub kind: String,
    pub source_id: String,
    pub run_on: String,
    pub status: String,
    pub version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraftPage {
    pub items: Vec<DueDraft>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDraftScheduleInput {
    pub kind: String,
    pub source_id: String,
    pub run_on: String,
    pub input_json: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledDueDraft {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedDueDraft {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustment {
    pub id: String,
    pub chart_id: String,
    pub primary_journal_id: String,
    pub source_version: i64,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub reversal_journal_id: Option<String>,
    pub reason: String,
    pub source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentPage {
    pub items: Vec<BookAdjustment>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentLineInput {
    pub account_id: String,
    pub description: Option<String>,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentPrepareInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub lines: Vec<BookAdjustmentLineInput>,
    pub primary_journal_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualSchedule {
    pub id: String,
    pub description: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub debit_code: String,
    pub debit_name: String,
    pub credit_code: String,
    pub credit_name: String,
    pub currency: String,
    pub total_minor: i64,
    pub start_date: String,
    pub end_date: String,
    pub next_run_date: String,
    pub frequency: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualRun {
    pub id: String,
    pub schedule_id: String,
    pub description: String,
    pub period_start: String,
    pub period_end: String,
    pub amount_minor: i64,
    pub currency: String,
    pub journal_id: String,
    pub schedule_version: i64,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualWorkspace {
    pub schedules: Vec<AccrualSchedule>,
    pub runs: Vec<AccrualRun>,
    pub accounts: Vec<AccrualAccount>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualScheduleInput {
    pub description: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub currency: String,
    pub total: String,
    pub start_date: String,
    pub end_date: String,
    pub frequency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedAccrual {
    pub id: String,
    pub description: String,
    pub status: String,
    pub version: i64,
    pub period_count: i64,
    pub total: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAccrual {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAccrualRun {
    pub id: String,
    pub schedule_id: String,
    pub journal_id: String,
    pub period_start: String,
    pub period_end: String,
    pub amount_minor: i64,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedAccrualRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosing {
    pub id: String,
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub profit_minor: i64,
    pub status: String,
    pub journal_id: Option<String>,
    pub reason: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingAccount {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingWorkspace {
    pub closings: Vec<YearClosing>,
    pub accounts: Vec<YearClosingAccount>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearClosingPrepareInput {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub period_id: String,
    pub retained_earnings_account_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedYearClosing {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub source_fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedYearClosing {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub profit_minor: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodPage {
    pub items: Vec<PeriodRef>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodClosePeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub close_version: i64,
    pub close_started_by: Option<String>,
    pub closed_by: Option<String>,
    pub reconciliation_hash: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeriodCloseReadiness {
    pub draft_journals: i64,
    pub draft_invoices: i64,
    pub unmatched_bank: i64,
    pub open_manufacturing: i64,
    pub pending_calculations: i64,
}

impl PeriodCloseReadiness {
    pub fn total(&self) -> i64 {
        self.draft_journals
            + self.draft_invoices
            + self.unmatched_bank
            + self.open_manufacturing
            + self.pending_calculations
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloseReconciliation {
    pub kind: String,
    pub account_id: String,
    pub account_code: String,
    pub account_name: String,
    pub chart_name: String,
    pub currency: String,
    pub ledger_minor: i64,
    pub source_minor: i64,
    pub difference_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCloseWorkspace {
    pub period: PeriodClosePeriod,
    pub readiness: PeriodCloseReadiness,
    pub pending_tax: i64,
    pub pending_source_tasks: i64,
    pub supplier_bills: i64,
    pub supplier_bank: i64,
    pub refunds: i64,
    pub reconciliations: Vec<CloseReconciliation>,
    pub vat_ready: Option<bool>,
    pub reconciliation_ready: bool,
    pub blockers: i64,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCloseResult {
    pub id: String,
    pub state: String,
    pub version: i64,
    pub reconciliation_hash: String,
    pub readiness: PeriodCloseReadiness,
    pub reconciliations: Vec<CloseReconciliation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCreateInput {
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcRun {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub version: i64,
    pub currency: String,
    pub currency_scale: i64,
    pub policy_id: Option<String>,
    pub policy_version: i64,
    pub period_id: Option<String>,
    pub source_hash: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub approved_by: Option<String>,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcCount {
    pub kind: String,
    pub status: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcLabel {
    pub kind: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcEvent {
    pub id: String,
    pub run_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub result_hash: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineWorkspace {
    pub runs: Vec<CalcRun>,
    pub counts: Vec<CalcCount>,
    pub periods: Vec<PeriodRef>,
    pub labels: Vec<CalcLabel>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcDetail {
    pub run: CalcRun,
    pub input: String,
    pub result: String,
    pub explanation: String,
    pub engine: Option<String>,
    pub events: Vec<CalcEvent>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedCalc {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBookTerms {
    pub chart_id: String,
    pub method: String,
    pub annual_rate_bps: Option<i64>,
    pub total_units: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyContent {
    pub asset_id: String,
    pub books: Vec<AssetBookTerms>,
    pub dimensions: Vec<(String, String)>,
}

impl AssetPolicyContent {
    pub fn uses_units(&self) -> bool {
        self.books
            .iter()
            .any(|book| book.method == "units_of_production")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBasisBook {
    pub chart_id: String,
    pub accumulated: String,
    pub units: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBasis {
    pub ordinal: i64,
    pub through_date: String,
    pub books: Vec<AssetPolicyBasisBook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicy {
    pub id: String,
    pub asset_id: String,
    pub parent_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub content: AssetPolicyContent,
    pub source_hash: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
    pub basis: Option<AssetPolicyBasis>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetRef {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub completed_depreciation_months: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBook {
    pub id: String,
    pub name: String,
    pub primary_chart_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunBook {
    pub chart_id: String,
    pub amount: String,
    pub accumulated: String,
    pub units: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunResult {
    pub ordinal: i64,
    pub units: i64,
    pub books: Vec<AssetPolicyRunBook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRun {
    pub id: String,
    pub asset_id: String,
    pub policy_id: String,
    pub ordinal: i64,
    pub entry_date: String,
    pub version: i64,
    pub status: String,
    pub result: AssetPolicyRunResult,
    pub journal_ids: Vec<String>,
    pub reversal_ids: Vec<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyWorkspace {
    pub policies: Vec<AssetPolicy>,
    pub runs: Vec<AssetPolicyRun>,
    pub assets: Vec<AssetRef>,
    pub books: Vec<AssetBook>,
    pub periods: Vec<PeriodRef>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBookInput {
    pub chart_id: String,
    pub method: String,
    pub annual_rate_bps: Option<i64>,
    pub total_units: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyPrepareInput {
    pub asset_id: String,
    pub expected_version: i64,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub effective_date: Option<String>,
    pub adopt_legacy: Option<bool>,
    pub books: Vec<AssetPolicyBookInput>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub depreciation_month: Option<String>,
    pub units: i64,
    pub usage_evidence: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyReversalInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAssetPolicy {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAssetPolicy {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: AssetPolicyRunResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfile {
    pub id: String,
    pub statutory_chart_id: String,
    pub chart_name: String,
    pub base_currency: String,
    pub standard: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
    pub tax_basis: String,
    pub inventory_policy: String,
    pub depreciation_policy: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfileWorkspace {
    pub profiles: Vec<AccountingProfile>,
    pub charts: Vec<ChartRef>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountingProfilePrepareInput {
    pub statutory_chart_id: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub eligibility_evidence: String,
    pub policy_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAccountingProfile {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAccountingProfile {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinanceError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for FinanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FinanceError::Unauthorized => write!(f, "unauthorized"),
            FinanceError::Forbidden(message) => write!(f, "forbidden: {message}"),
            FinanceError::NotFound => write!(f, "not found"),
            FinanceError::Conflict(message) => write!(f, "conflict: {message}"),
            FinanceError::Unavailable(message) => write!(f, "unavailable: {message}"),
            FinanceError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for FinanceError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, FinanceError>> + Send + 'a>>;

pub trait FinancePort: Send + Sync {
    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage>;
    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>>;
    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage>;
    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>>;
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move { Ok(Access::none()) })
    }
    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal detail is not available on this connection".into(),
            ))
        })
    }
    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "invoice detail is not available on this connection".into(),
            ))
        })
    }
    fn void_invoice<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, Voided> {
        let _ = (id, expected_version, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "invoice void is not available on this connection".into(),
            ))
        })
    }
    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "chart list is not available on this connection".into(),
            ))
        })
    }
    fn list_periods<'a>(&'a self) -> Fut<'a, Vec<PeriodRef>> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period list is not available on this connection".into(),
            ))
        })
    }
    fn list_accounts<'a>(&'a self, chart_id: &'a str) -> Fut<'a, Vec<AccountRef>> {
        let _ = chart_id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "chart accounts are not available on this connection".into(),
            ))
        })
    }
    fn create_journal<'a>(
        &'a self,
        input: &'a JournalDraftInput,
        base_currency: &'a str,
        key: &'a str,
    ) -> Fut<'a, CreatedJournal> {
        let _ = (input, base_currency, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal create is not available on this connection".into(),
            ))
        })
    }
    fn edit_journal<'a>(
        &'a self,
        id: &'a str,
        input: &'a JournalDraftInput,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, EditedJournal> {
        let _ = (id, input, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal correction is not available on this connection".into(),
            ))
        })
    }
    fn reverse_journal<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        period_id: &'a str,
        entry_date: &'a str,
        memo: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReversedJournal> {
        let _ = (id, expected_version, period_id, entry_date, memo, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal reversal is not available on this connection".into(),
            ))
        })
    }
    fn post_journal<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PostedJournal> {
        let _ = (id, expected_version, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "journal posting is not available on this connection".into(),
            ))
        })
    }
    fn list_bank_transactions<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, BankPage> {
        let _ = cursor;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank transactions are not available on this connection".into(),
            ))
        })
    }
    fn get_bank_match<'a>(&'a self, id: &'a str) -> Fut<'a, BankMatch> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank match candidates are not available on this connection".into(),
            ))
        })
    }
    fn reconcile_bank<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        matched_id: &'a str,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reconciled> {
        let _ = (id, expected_version, matched_id, proof, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank reconciliation is not available on this connection".into(),
            ))
        })
    }
    fn list_refunds<'a>(&'a self) -> Fut<'a, RefundPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund list is not available on this connection".into(),
            ))
        })
    }
    fn get_refund_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund detail is not available on this connection".into(),
            ))
        })
    }
    fn approve_refund<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        beneficiary_name: &'a str,
        beneficiary_account: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApprovedRefund> {
        let _ = (
            id,
            expected_version,
            reason,
            beneficiary_name,
            beneficiary_account,
            key,
        );
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund approval is not available on this connection".into(),
            ))
        })
    }
    fn get_refund_payout_context<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundPayoutContext>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund payout options are not available on this connection".into(),
            ))
        })
    }
    fn prepare_refund_instruction<'a>(
        &'a self,
        id: &'a str,
        input: &'a RefundInstructionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedRefundInstruction> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund instruction prepare is not available on this connection".into(),
            ))
        })
    }
    fn get_refund_confirm_context<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<RefundConfirmContext>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund confirmation options are not available on this connection".into(),
            ))
        })
    }
    fn export_refund_instructions<'a>(
        &'a self,
        items: &'a [RefundExportItem],
        key: &'a str,
    ) -> Fut<'a, RefundExport> {
        let _ = (items, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund export is not available on this connection".into(),
            ))
        })
    }
    fn confirm_refund_instruction<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        bank_transaction_id: &'a str,
        bank_version: i64,
        period_id: &'a str,
        bank_reference: &'a str,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ConfirmedRefund> {
        let _ = (
            id,
            expected_version,
            bank_transaction_id,
            bank_version,
            period_id,
            bank_reference,
            evidence,
            key,
        );
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund confirmation is not available on this connection".into(),
            ))
        })
    }
    fn record_refund_exception<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        outcome: &'a str,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ExceptedRefund> {
        let _ = (id, expected_version, outcome, evidence, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund exception is not available on this connection".into(),
            ))
        })
    }
    fn list_payments<'a>(&'a self) -> Fut<'a, PaymentPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "payment list is not available on this connection".into(),
            ))
        })
    }
    fn get_payment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PaymentDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "payment detail is not available on this connection".into(),
            ))
        })
    }
    fn approve_payment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedPayment> {
        let _ = (id, expected_version, proof, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "payment approval is not available on this connection".into(),
            ))
        })
    }
    fn release_payment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedPayment> {
        let _ = (id, expected_version, proof, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "payment release is not available on this connection".into(),
            ))
        })
    }
    fn get_book_workspace<'a>(&'a self) -> Fut<'a, BookWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book workspace is not available on this connection".into(),
            ))
        })
    }
    fn create_book_rule<'a>(
        &'a self,
        input: &'a BookRulePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBookRule> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book rule create is not available on this connection".into(),
            ))
        })
    }
    fn create_dimension<'a>(
        &'a self,
        input: &'a DimensionCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedDimension> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "dimension create is not available on this connection".into(),
            ))
        })
    }
    fn approve_book_rule<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookRule> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book rule approval is not available on this connection".into(),
            ))
        })
    }
    fn reject_book_rule<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookRule> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book rule rejection is not available on this connection".into(),
            ))
        })
    }
    fn list_due_drafts<'a>(&'a self) -> Fut<'a, DueDraftPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "due draft list is not available on this connection".into(),
            ))
        })
    }
    fn schedule_due_draft<'a>(
        &'a self,
        input: &'a DueDraftScheduleInput,
        key: &'a str,
    ) -> Fut<'a, ScheduledDueDraft> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "due draft schedule is not available on this connection".into(),
            ))
        })
    }
    fn retry_due_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedDueDraft> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "due draft retry is not available on this connection".into(),
            ))
        })
    }
    fn cancel_due_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedDueDraft> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "due draft cancel is not available on this connection".into(),
            ))
        })
    }
    fn list_book_adjustments<'a>(&'a self) -> Fut<'a, BookAdjustmentPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book adjustment list is not available on this connection".into(),
            ))
        })
    }
    fn create_book_adjustment<'a>(
        &'a self,
        input: &'a BookAdjustmentPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBookAdjustment> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book adjustment create is not available on this connection".into(),
            ))
        })
    }
    fn post_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookAdjustment> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book adjustment posting is not available on this connection".into(),
            ))
        })
    }
    fn reject_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookAdjustment> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book adjustment rejection is not available on this connection".into(),
            ))
        })
    }
    fn reverse_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        period_id: &'a str,
        entry_date: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReversedBookAdjustment> {
        let _ = (id, expected_version, reason, period_id, entry_date, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "book adjustment reversal is not available on this connection".into(),
            ))
        })
    }
    fn get_accrual_workspace<'a>(&'a self) -> Fut<'a, AccrualWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual workspace is not available on this connection".into(),
            ))
        })
    }
    fn create_accrual<'a>(
        &'a self,
        input: &'a AccrualScheduleInput,
        key: &'a str,
    ) -> Fut<'a, CreatedAccrual> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual create is not available on this connection".into(),
            ))
        })
    }
    fn approve_accrual<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccrual> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual approval is not available on this connection".into(),
            ))
        })
    }
    fn cancel_accrual<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccrual> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual cancel is not available on this connection".into(),
            ))
        })
    }
    fn prepare_accrual_run<'a>(
        &'a self,
        schedule_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, PreparedAccrualRun> {
        let _ = (schedule_id, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual run prepare is not available on this connection".into(),
            ))
        })
    }
    fn post_accrual_run<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PostedAccrualRun> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual run post is not available on this connection".into(),
            ))
        })
    }
    fn get_year_closing_workspace<'a>(
        &'a self,
        chart_id: &'a str,
    ) -> Fut<'a, YearClosingWorkspace> {
        let _ = chart_id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "year closing workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_year_closing<'a>(
        &'a self,
        input: &'a YearClosingPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedYearClosing> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "year closing prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_year_closing<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedYearClosing> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "year closing decision is not available on this connection".into(),
            ))
        })
    }
    fn get_accounting_profile_workspace<'a>(&'a self) -> Fut<'a, AccountingProfileWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accounting profile workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_accounting_profile<'a>(
        &'a self,
        input: &'a AccountingProfilePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAccountingProfile> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accounting profile prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_accounting_profile<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccountingProfile> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accounting profile decision is not available on this connection".into(),
            ))
        })
    }
    fn list_periods_all<'a>(&'a self) -> Fut<'a, PeriodPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period list is not available on this connection".into(),
            ))
        })
    }
    fn get_period_close_workspace<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, PeriodCloseWorkspace> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period close workspace is not available on this connection".into(),
            ))
        })
    }
    fn create_period<'a>(
        &'a self,
        input: &'a PeriodCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedPeriod> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period create is not available on this connection".into(),
            ))
        })
    }
    fn begin_period_close<'a>(
        &'a self,
        id: &'a str,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        let _ = (id, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period close begin is not available on this connection".into(),
            ))
        })
    }
    fn cancel_period_close<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period close cancel is not available on this connection".into(),
            ))
        })
    }
    fn close_period<'a>(
        &'a self,
        id: &'a str,
        proof: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        let _ = (id, proof, expected_version, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period close approval is not available on this connection".into(),
            ))
        })
    }
    fn reopen_period<'a>(
        &'a self,
        id: &'a str,
        proof: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        let _ = (id, proof, expected_version, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "period reopen is not available on this connection".into(),
            ))
        })
    }
    fn get_engine_workspace<'a>(&'a self) -> Fut<'a, EngineWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "calculation engine workspace is not available on this connection".into(),
            ))
        })
    }
    fn get_calc_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CalcDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "calculation run detail is not available on this connection".into(),
            ))
        })
    }
    fn decide_calc<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedCalc> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "calculation decision is not available on this connection".into(),
            ))
        })
    }
    fn get_asset_policy_workspace<'a>(&'a self) -> Fut<'a, AssetPolicyWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset policy workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_asset_policy<'a>(
        &'a self,
        input: &'a AssetPolicyPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAssetPolicy> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset policy prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_asset_policy<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAssetPolicy> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset policy decision is not available on this connection".into(),
            ))
        })
    }
    fn prepare_asset_run<'a>(
        &'a self,
        policy_id: &'a str,
        input: &'a AssetPolicyRunInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAssetPolicyRun> {
        let _ = (policy_id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset depreciation run prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_asset_run<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAssetPolicyRun> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset depreciation run decision is not available on this connection".into(),
            ))
        })
    }
    fn reverse_asset_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a AssetPolicyReversalInput,
        key: &'a str,
    ) -> Fut<'a, ReversedAssetPolicyRun> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "asset depreciation reversal is not available on this connection".into(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpFinancePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
    seen: std::sync::Mutex<Access>,
}

impl<T: Transport> HttpFinancePort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
            seen: std::sync::Mutex::new(Access::none()),
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        if let Ok(mut slot) = self.seen.lock() {
            *slot = Access::none();
        }
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/finance{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            if let Some(access) = access_of_body(&reply.body) {
                if let Ok(mut slot) = self.seen.lock() {
                    *slot = access;
                }
            }
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, FinanceError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(|message| FetchError::Transport(message).into_error())?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, FinanceError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn invoice_rows(
        &self,
        cursor: Option<&str>,
    ) -> Result<(Vec<Value>, Option<String>, Access), FinanceError> {
        let suffix = format!("/invoices{}", cursor_suffix(cursor));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let rows = rows_of(&data, "items", "invoice")?.clone();
        let next = cursor_of(&data, "invoice")?;
        let access = access_of_body(&reply.body).unwrap_or_default();
        Ok((rows, next, access))
    }

    fn invoice_page(&self, cursor: Option<&str>) -> Result<InvoicePage, FinanceError> {
        let (rows, next, access) = self.invoice_rows(cursor)?;
        let items = rows
            .iter()
            .map(|row| {
                invoice_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed invoice row".into()))
            })
            .collect::<Result<Vec<Invoice>, FinanceError>>()?;
        Ok(InvoicePage {
            items,
            next_cursor: next,
            access,
        })
    }

    fn journal_page(&self, cursor: Option<&str>) -> Result<JournalPage, FinanceError> {
        let suffix = format!("/journals{}", cursor_suffix(cursor));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let items = rows_of(&data, "journals", "journal")?
            .iter()
            .map(|row| {
                let total = req_minor(row, "debit")
                    .ok_or_else(|| FinanceError::Unavailable("malformed journal row".into()))?;
                journal_of(row, total)
                    .ok_or_else(|| FinanceError::Unavailable("malformed journal row".into()))
            })
            .collect::<Result<Vec<Journal>, FinanceError>>()?;
        Ok(JournalPage {
            items,
            next_cursor: cursor_of(&data, "journal")?,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn bank_page(&self, cursor: Option<&str>) -> Result<BankPage, FinanceError> {
        let suffix = match cursor.filter(|value| !value.is_empty()) {
            Some(value) => format!("/bank?view=unmatched&transactionCursor={}", escape(value)),
            None => "/bank?view=unmatched".to_owned(),
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let items = rows_of(&data, "transactions", "bank transaction")?
            .iter()
            .map(|row| {
                bank_txn_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed bank transaction".into()))
            })
            .collect::<Result<Vec<BankTransaction>, FinanceError>>()?;
        let page = data
            .get("transactionPage")
            .filter(|value| !value.is_null())
            .ok_or_else(|| FinanceError::Unavailable("malformed bank transaction page".into()))?;
        Ok(BankPage {
            items,
            next_cursor: cursor_of(page, "bank transaction")?,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn bank_match(&self, id: &str) -> Result<BankMatch, FinanceError> {
        let suffix = format!("/bank?match={}", escape(id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let mut found = bank_match_of(&data, id)?;
        found.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(found)
    }

    fn invoice_by_id(&self, id: &str) -> Result<Option<InvoiceDetail>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("invoice id is required".into()));
        }
        let suffix = format!("/invoices/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["INVOICE_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let raw = data
            .get("invoice")
            .filter(|value| !value.is_null())
            .ok_or_else(|| FinanceError::Unavailable("malformed invoice row".into()))?;
        let mut detail = invoice_detail_of(raw, id)?;
        detail.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(Some(detail))
    }

    fn journal_by_id(&self, id: &str) -> Result<Option<JournalDetail>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("journal id is required".into()));
        }
        let suffix = format!("/journals/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["JOURNAL_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let mut detail = journal_detail_of(&data, id)?;
        detail.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(Some(detail))
    }

    fn refund_page(&self) -> Result<RefundPage, FinanceError> {
        let reply = self.get("/refunds")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing refund list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                refund_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed refund row".into()))
            })
            .collect::<Result<Vec<Refund>, FinanceError>>()?;
        Ok(RefundPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn refund_by_id(&self, id: &str) -> Result<Option<RefundDetail>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("refund id is required".into()));
        }
        let suffix = format!("/refunds/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["REFUND_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let mut detail = refund_detail_of(&data, id)?;
        detail.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(Some(detail))
    }

    fn refund_payout_by_id(&self, id: &str) -> Result<Option<RefundPayoutContext>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("refund id is required".into()));
        }
        let suffix = format!("/refunds/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["REFUND_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let mut context = refund_payout_context_of(&data, id)?;
        context.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(Some(context))
    }

    fn refund_prepare(
        &self,
        id: &str,
        input: &RefundInstructionInput,
        key: &str,
    ) -> Result<PreparedRefundInstruction, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("refund id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = refund_instruction_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/refunds/{}/instructions", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        prepared_refund_instruction_of(&data_of(&reply.body)?, id)
    }

    fn refund_confirm_by_id(&self, id: &str) -> Result<Option<RefundConfirmContext>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("refund id is required".into()));
        }
        let suffix = format!("/refunds/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["REFUND_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let mut context = refund_confirm_context_of(&data, id)?;
        context.access = access_of_body(&reply.body).unwrap_or_default();
        Ok(Some(context))
    }

    fn refund_export(&self, items: &[RefundExportItem], key: &str) -> Result<RefundExport, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = refund_export_body(items).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/refund-instructions/export", &body, &extra)?;
        refund_export_of(&data_of(&reply.body)?, items.len())
    }

    fn refund_confirm(
        &self,
        id: &str,
        expected_version: i64,
        bank_transaction_id: &str,
        bank_version: i64,
        period_id: &str,
        bank_reference: &str,
        evidence: &str,
        key: &str,
    ) -> Result<ConfirmedRefund, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instruction id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = refund_confirm_body(
            expected_version,
            bank_transaction_id,
            bank_version,
            period_id,
            bank_reference,
            evidence,
        )
        .map_err(FinanceError::Invalid)?;
        let suffix = format!("/refund-instructions/{}/confirm", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        confirmed_refund_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            bank_transaction_id.trim(),
        )
    }

    fn refund_exception(
        &self,
        id: &str,
        expected_version: i64,
        outcome: &str,
        evidence: &str,
        key: &str,
    ) -> Result<ExceptedRefund, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instruction id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = refund_exception_body(expected_version, outcome, evidence)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/refund-instructions/{}/exception", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        excepted_refund_of(&data_of(&reply.body)?, id, expected_version, outcome.trim())
    }

    fn payment_page(&self) -> Result<PaymentPage, FinanceError> {
        let reply = self.get("/payments")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing payment list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                payment_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed payment row".into()))
            })
            .collect::<Result<Vec<Payment>, FinanceError>>()?;
        Ok(PaymentPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn payment_by_id(&self, id: &str) -> Result<Option<PaymentDetail>, FinanceError> {
        if id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        let suffix = format!("/payments/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PAYMENT_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let mut detail = payment_detail_of(&data, id)?;
        detail.access = access_of_body(&reply.body).unwrap_or_default();
        detail.current_user_id = context_user_id(&reply.body);
        Ok(Some(detail))
    }

    fn payment_decision(
        &self,
        id: &str,
        expected_version: i64,
        proof: &str,
        key: &str,
        approve: bool,
    ) -> Result<DecidedPayment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            decision_body(expected_version, proof, approve).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/payments/{}/{}",
            escape(id),
            if approve { "approve" } else { "release" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if approve { "approved" } else { "released" },
        )
    }

    fn book_workspace(&self) -> Result<BookWorkspace, FinanceError> {
        let reply = self.get("/book-mappings")?;
        let data = data_of(&reply.body)?;
        book_workspace_of(&data, access_of_body(&reply.body).unwrap_or_default())
    }

    fn create_book(
        &self,
        input: &BookRulePrepareInput,
        key: &str,
    ) -> Result<PreparedBookRule, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = book_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/book-mappings", &body, &extra)?;
        prepared_book_of(&data_of(&reply.body)?)
    }

    fn dimension_create(
        &self,
        input: &DimensionCreateInput,
        key: &str,
    ) -> Result<CreatedDimension, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = dimension_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/dimensions", &body, &extra)?;
        created_dimension_of(&data_of(&reply.body)?)
    }

    fn book_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        approve: bool,
    ) -> Result<DecidedBookRule, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("book rule id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = book_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/book-mappings/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_book_of(&data_of(&reply.body)?, id, expected_version, approve)
    }

    fn due_page(&self) -> Result<DueDraftPage, FinanceError> {
        let reply = self.get("/due-drafts")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing due draft list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                due_draft_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed due draft row".into()))
            })
            .collect::<Result<Vec<DueDraft>, FinanceError>>()?;
        Ok(DueDraftPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn schedule_due(
        &self,
        input: &DueDraftScheduleInput,
        key: &str,
    ) -> Result<ScheduledDueDraft, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = due_schedule_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/due-drafts", &body, &extra)?;
        scheduled_due_of(&data_of(&reply.body)?)
    }

    fn due_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        retry: bool,
    ) -> Result<DecidedDueDraft, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("due draft id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = due_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/due-drafts/{}/{}",
            escape(id),
            if retry { "retry" } else { "cancel" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_due_of(&data_of(&reply.body)?, id, expected_version, retry)
    }

    fn adjustment_page(&self) -> Result<BookAdjustmentPage, FinanceError> {
        let reply = self.get("/book-adjustments")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing book adjustment list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                book_adjustment_of(row).ok_or_else(|| {
                    FinanceError::Unavailable("malformed book adjustment row".into())
                })
            })
            .collect::<Result<Vec<BookAdjustment>, FinanceError>>()?;
        Ok(BookAdjustmentPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn create_adjustment(
        &self,
        input: &BookAdjustmentPrepareInput,
        key: &str,
    ) -> Result<PreparedBookAdjustment, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = adjustment_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/book-adjustments", &body, &extra)?;
        prepared_adjustment_of(&data_of(&reply.body)?)
    }

    fn adjustment_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        post: bool,
    ) -> Result<DecidedBookAdjustment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "book adjustment id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            adjustment_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/book-adjustments/{}/{}",
            escape(id),
            if post { "post" } else { "reject" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_adjustment_of(&data_of(&reply.body)?, id, expected_version, post)
    }

    fn reverse_adjustment(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        period_id: &str,
        entry_date: &str,
        key: &str,
    ) -> Result<ReversedBookAdjustment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "book adjustment id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = adjustment_reverse_body(expected_version, reason, period_id, entry_date)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/book-adjustments/{}/reverse", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        reversed_adjustment_of(&data_of(&reply.body)?, id, expected_version)
    }

    fn accrual_workspace(&self) -> Result<AccrualWorkspace, FinanceError> {
        let reply = self.get("/accrual-schedules")?;
        let data = data_of(&reply.body)?;
        accrual_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn create_accrual(
        &self,
        input: &AccrualScheduleInput,
        key: &str,
    ) -> Result<CreatedAccrual, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = accrual_create_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/accrual-schedules", &body, &extra)?;
        created_accrual_of(&data_of(&reply.body)?, input)
    }

    fn accrual_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        approve: bool,
    ) -> Result<DecidedAccrual, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "accrual schedule id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            accrual_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/accrual-schedules/{}/{}",
            escape(id),
            if approve { "approve" } else { "cancel" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_accrual_of(&data_of(&reply.body)?, id, expected_version, approve)
    }

    fn prepare_run(
        &self,
        schedule_id: &str,
        key: &str,
    ) -> Result<PreparedAccrualRun, FinanceError> {
        let id = schedule_id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "accrual schedule id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let suffix = format!("/accrual-schedules/{}/prepare", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, "{}", &extra)?;
        prepared_run_of(&data_of(&reply.body)?, id)
    }

    fn post_run(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<PostedAccrualRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("accrual run id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            accrual_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!("/accrual-runs/{}/post", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        posted_run_of(&data_of(&reply.body)?, id, expected_version)
    }

    fn year_workspace(&self, chart_id: &str) -> Result<YearClosingWorkspace, FinanceError> {
        let chart_id = chart_id.trim();
        if chart_id.is_empty() {
            return Err(FinanceError::Invalid("chart is required".into()));
        }
        let suffix = format!("/year-closings?chartId={}", escape(chart_id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        year_closing_workspace_of(
            &data,
            chart_id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn year_prepare(
        &self,
        input: &YearClosingPrepareInput,
        key: &str,
    ) -> Result<PreparedYearClosing, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = year_closing_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/year-closings", &body, &extra)?;
        prepared_year_closing_of(&data_of(&reply.body)?)
    }

    fn year_decide(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedYearClosing, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("year closing id is required".into()));
        }
        let action = year_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown year closing action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            year_closing_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!("/year-closings/{}/{action}", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_year_closing_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    fn profile_workspace_load(&self) -> Result<AccountingProfileWorkspace, FinanceError> {
        let malformed = || FinanceError::Unavailable("malformed accounting profile workspace".into());
        let profiles_reply = self.get("/accounting-profiles")?;
        let profiles_data = data_of(&profiles_reply.body)?;
        let profile_rows = profiles_data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing accounting profile list".into()))?;
        let profiles = profile_rows
            .iter()
            .map(|row| accounting_profile_of(row).ok_or_else(malformed))
            .collect::<Result<Vec<AccountingProfile>, FinanceError>>()?;
        let charts_reply = self.get("/charts")?;
        let charts_data = data_of(&charts_reply.body)?;
        let chart_rows = charts_data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing chart list".into()))?;
        let mut charts = Vec::new();
        for row in chart_rows {
            let chart = chart_of(row).ok_or_else(malformed)?;
            if chart.status == "active" {
                charts.push(chart);
            }
        }
        Ok(AccountingProfileWorkspace {
            profiles,
            charts,
            access: access_of_body(&profiles_reply.body)
                .or_else(|| access_of_body(&charts_reply.body))
                .unwrap_or_default(),
            current_user_id: context_user_id(&profiles_reply.body)
                .or_else(|| context_user_id(&charts_reply.body)),
        })
    }

    fn profile_prepare_call(
        &self,
        input: &AccountingProfilePrepareInput,
        key: &str,
    ) -> Result<PreparedAccountingProfile, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = profile_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/accounting-profiles", &body, &extra)?;
        prepared_profile_of(&data_of(&reply.body)?)
    }

    fn profile_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAccountingProfile, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("accounting profile id is required".into()));
        }
        let action = profile_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown accounting profile action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = profile_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!("/accounting-profiles/{}/{action}", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_profile_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    fn periods_all_page(&self) -> Result<PeriodPage, FinanceError> {
        let reply = self.get("/periods")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing period list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                period_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed period row".into()))
            })
            .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
        Ok(PeriodPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn period_close_workspace_load(
        &self,
        id: &str,
    ) -> Result<PeriodCloseWorkspace, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        let suffix = format!("/periods/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PERIOD_NOT_FOUND"])? else {
            return Err(FinanceError::NotFound);
        };
        let data = data_of(&reply.body)?;
        period_close_workspace_of(
            &data,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn period_create_call(
        &self,
        input: &PeriodCreateInput,
        key: &str,
    ) -> Result<CreatedPeriod, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = period_create_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/periods", &body, &extra)?;
        created_period_of(&data_of(&reply.body)?, input)
    }

    fn period_begin_call(
        &self,
        id: &str,
        key: &str,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/periods/{}/begin-close", escape(id));
        let reply = self.post(&suffix, "", &extra)?;
        period_close_result_of(&data_of(&reply.body)?, id, "begin", None)
    }

    fn period_cancel_call(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            period_cancel_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/periods/{}/cancel-close", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        period_close_result_of(
            &data_of(&reply.body)?,
            id,
            "cancel",
            Some(expected_version),
        )
    }

    fn period_proof_call(
        &self,
        id: &str,
        proof: &str,
        expected_version: i64,
        key: &str,
        close: bool,
    ) -> Result<PeriodCloseResult, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("period id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            period_proof_body(expected_version, proof).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!(
            "/periods/{}/{}",
            escape(id),
            if close { "close" } else { "reopen" }
        );
        let reply = self.post(&suffix, &body, &extra)?;
        period_close_result_of(
            &data_of(&reply.body)?,
            id,
            if close { "close" } else { "reopen" },
            Some(expected_version),
        )
    }

    fn engine_workspace_load(&self) -> Result<EngineWorkspace, FinanceError> {
        let reply = self.get("/engines")?;
        let data = data_of(&reply.body)?;
        engine_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn calc_detail_load(&self, id: &str) -> Result<Option<CalcDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("calculation run id is required".into()));
        }
        let suffix = format!("/calculation-runs/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["CALCULATION_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(calc_detail_of(
            &data,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    fn calc_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedCalc, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("calculation run id is required".into()));
        }
        let action = calc_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown calculation action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            calc_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/calculation-runs/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_calc_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    fn asset_workspace_load(&self) -> Result<AssetPolicyWorkspace, FinanceError> {
        let reply = self.get("/asset-policies")?;
        let data = data_of(&reply.body)?;
        asset_policy_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn asset_prepare_call(
        &self,
        input: &AssetPolicyPrepareInput,
        key: &str,
    ) -> Result<PreparedAssetPolicy, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/asset-policies", &body, &extra)?;
        prepared_asset_policy_of(&data_of(&reply.body)?)
    }

    fn asset_policy_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAssetPolicy, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy id is required".into()));
        }
        let action = asset_policy_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown asset policy action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            asset_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policies/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_asset_policy_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    fn asset_run_prepare_call(
        &self,
        policy_id: &str,
        input: &AssetPolicyRunInput,
        key: &str,
    ) -> Result<PreparedAssetPolicyRun, FinanceError> {
        let policy_id = policy_id.trim();
        if policy_id.is_empty() {
            return Err(FinanceError::Invalid("asset policy id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_run_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policies/{}/runs", escape(policy_id));
        let reply = self.post(&suffix, &body, &extra)?;
        prepared_asset_run_of(&data_of(&reply.body)?)
    }

    fn asset_run_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAssetPolicyRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy run id is required".into()));
        }
        let action = asset_run_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown asset run action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            asset_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policy-runs/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_asset_run_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    fn asset_reverse_call(
        &self,
        id: &str,
        input: &AssetPolicyReversalInput,
        key: &str,
    ) -> Result<ReversedAssetPolicyRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy run id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_reverse_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policy-runs/{}/reverse", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        reversed_asset_run_of(&data_of(&reply.body)?, id, input.expected_version)
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> FinanceError {
        match self {
            FetchError::Transport(message) => FinanceError::Unavailable(message),
            FetchError::Invalid(message) => FinanceError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => FinanceError::Unauthorized,
                403 => FinanceError::Forbidden(message),
                404 => FinanceError::NotFound,
                409 => FinanceError::Conflict(message),
                400 | 422 => FinanceError::Invalid(message),
                _ => FinanceError::Unavailable(message),
            },
        }
    }
}

fn req_text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn req_minor(row: &Value, key: &str) -> Option<i64> {
    row.get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value >= -MAX_MINOR && *value <= MAX_MINOR)
}

fn opt_str(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => None,
    }
}

fn invoice_of(row: &Value) -> Option<Invoice> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Invoice {
        id,
        number: req_text(row, "invoice_number")?,
        counterparty: req_text(row, "party_name")?,
        total_minor: req_minor(row, "total_minor")?,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

fn journal_of(row: &Value, total_minor: i64) -> Option<Journal> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(Journal {
        id,
        number: req_text(row, "journal_number")?,
        memo: req_text(row, "memo")?,
        total_minor,
        currency: req_text(row, "currency")?,
        state: req_text(row, "status")?,
    })
}

fn rows_of<'a>(data: &'a Value, key: &str, label: &str) -> Result<&'a Vec<Value>, FinanceError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| FinanceError::Unavailable(format!("missing {label} list")))
}

fn cursor_of(data: &Value, label: &str) -> Result<Option<String>, FinanceError> {
    match data.get("nextCursor") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        _ => Err(FinanceError::Unavailable(format!(
            "malformed {label} cursor"
        ))),
    }
}

fn opt_minor(row: &Value, key: &str) -> Result<i64, FinanceError> {
    match row.get(key) {
        None => Ok(0),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(amount) if amount >= 0 && amount <= MAX_MINOR => Ok(amount),
            _ => Err(FinanceError::Unavailable("malformed journal line".into())),
        },
        Some(_) => Err(FinanceError::Unavailable("malformed journal line".into())),
    }
}

fn journal_lines(lines: &[Value]) -> Result<Vec<JournalLine>, FinanceError> {
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let debit_minor = match req_minor(line, "debit_minor") {
            Some(amount) if amount >= 0 => amount,
            _ => return Err(FinanceError::Unavailable("malformed journal line".into())),
        };
        let account_id = req_text(line, "account_id")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
        let malformed = || FinanceError::Unavailable("malformed journal line".into());
        out.push(JournalLine {
            account_id,
            account_code: opt_str(line, "code").ok_or_else(malformed)?,
            account_name: opt_str(line, "name").ok_or_else(malformed)?,
            description: opt_str(line, "description").ok_or_else(malformed)?,
            debit_minor,
            credit_minor: opt_minor(line, "credit_minor")?,
        });
    }
    Ok(out)
}

fn opt_present_minor(row: &Value, key: &str) -> Result<Option<i64>, FinanceError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(_)) => req_minor(row, key)
            .map(Some)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal".into())),
        Some(_) => Err(FinanceError::Unavailable("malformed journal".into())),
    }
}

fn opt_present_text(row: &Value, key: &str) -> Result<Option<String>, FinanceError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
        Some(Value::String(_)) => Ok(None),
        Some(_) => Err(FinanceError::Unavailable("malformed journal".into())),
    }
}

fn journal_detail_of(data: &Value, id: &str) -> Result<JournalDetail, FinanceError> {
    let raw = data
        .get("journal")
        .ok_or_else(|| FinanceError::Unavailable("missing journal".into()))?;
    let lines = journal_lines(
        data.get("lines")
            .and_then(Value::as_array)
            .ok_or_else(|| FinanceError::Unavailable("missing journal lines".into()))?,
    )?;
    let mut debit_total = 0i64;
    let mut credit_total = 0i64;
    for line in &lines {
        debit_total = debit_total
            .checked_add(line.debit_minor)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
        credit_total = credit_total
            .checked_add(line.credit_minor)
            .ok_or_else(|| FinanceError::Unavailable("malformed journal line".into()))?;
    }
    let journal = journal_of(raw, debit_total)
        .ok_or_else(|| FinanceError::Unavailable("malformed journal".into()))?;
    if journal.id != id {
        return Err(FinanceError::Unavailable("journal id mismatch".into()));
    }
    let version = opt_present_minor(raw, "version")?;
    if version.is_some_and(|value| value < 1) {
        return Err(FinanceError::Unavailable("malformed journal".into()));
    }
    let fx_rate_micros = opt_present_minor(raw, "fx_rate_micros")?;
    if fx_rate_micros.is_some_and(|value| !(1..=1_000_000_000_000).contains(&value)) {
        return Err(FinanceError::Unavailable("malformed journal".into()));
    }
    let is_opening = match opt_present_minor(raw, "is_opening")? {
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(_) => return Err(FinanceError::Unavailable("malformed journal".into())),
        None => None,
    };
    Ok(JournalDetail {
        journal,
        lines,
        debit_total,
        credit_total,
        version,
        chart_id: opt_present_text(raw, "chart_id")?,
        period_id: opt_present_text(raw, "period_id")?,
        entry_date: opt_present_text(raw, "entry_date")?,
        source_type: opt_present_text(raw, "source_type")?,
        source_id: opt_present_text(raw, "source_id")?,
        is_opening,
        fx_rate_micros,
        access: Access::none(),
    })
}

fn invoice_detail_of(row: &Value, id: &str) -> Result<InvoiceDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed invoice row".into());
    let invoice = invoice_of(row).ok_or_else(malformed)?;
    if invoice.id != id {
        return Err(malformed());
    }
    let version = req_minor(row, "version")
        .filter(|value| *value >= 1)
        .ok_or_else(malformed)?;
    let kind = req_text(row, "kind")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    Ok(InvoiceDetail {
        invoice,
        version,
        kind,
        source_type: opt_str(row, "source_type").ok_or_else(malformed)?,
        access: Access::none(),
    })
}

fn voided_of(data: &Value, id: &str) -> Result<Voided, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed void result".into());
    let voided = Voided {
        id: req_text(data, "id").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if voided.id != id || voided.status != "voided" {
        return Err(malformed());
    }
    Ok(voided)
}

const MAX_MINOR: i64 = 9_007_199_254_740_991;

pub fn parse_minor(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty()
                || fraction.len() > 2
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            (whole, fraction)
        }
        None => (text, ""),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole_minor = whole.parse::<i64>().ok()?.checked_mul(100)?;
    let fraction_minor: i64 = if fraction.is_empty() {
        0
    } else if fraction.len() == 1 {
        i64::from(fraction.as_bytes()[0] - b'0') * 10
    } else {
        fraction.parse().ok()?
    };
    let minor = whole_minor.checked_add(fraction_minor)?;
    if minor > MAX_MINOR {
        return None;
    }
    Some(minor)
}

pub fn minor_text(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    format!("{sign}{}.{:02}", abs / 100, abs % 100)
}

pub fn parse_fx_micros(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty()
                || fraction.len() > 6
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            (whole, fraction)
        }
        None => (text, ""),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let whole_micros = whole.parse::<i64>().ok()?.checked_mul(1_000_000)?;
    let mut padded = fraction.to_owned();
    while padded.len() < 6 {
        padded.push('0');
    }
    let fraction_micros: i64 = if padded.is_empty() {
        0
    } else {
        padded.parse().ok()?
    };
    let micros = whole_micros.checked_add(fraction_micros)?;
    if !(1..=1_000_000_000_000).contains(&micros) {
        return None;
    }
    Some(micros)
}

fn fx_text(micros: i64) -> String {
    let whole = micros / 1_000_000;
    let fraction = micros % 1_000_000;
    if fraction == 0 {
        return whole.to_string();
    }
    let frac = format!("{fraction:06}").trim_end_matches('0').to_owned();
    format!("{whole}.{frac}")
}

pub fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = match text[0..4].parse() {
        Ok(value) => value,
        Err(_) => return false,
    };
    let month: u32 = match text[5..7].parse() {
        Ok(value) => value,
        Err(_) => return false,
    };
    let day: u32 = match text[8..10].parse() {
        Ok(value) => value,
        Err(_) => return false,
    };
    if year < 1 || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= days
}

pub fn draft_totals(lines: &[JournalLineDraft]) -> Option<(i64, i64)> {
    let mut debit = 0i64;
    let mut credit = 0i64;
    for line in lines {
        debit = debit.checked_add(line.debit_minor)?;
        credit = credit.checked_add(line.credit_minor)?;
    }
    Some((debit, credit))
}

pub fn validate_journal(input: &JournalDraftInput, base_currency: &str) -> Result<(), String> {
    if input.chart_id.trim().is_empty() || input.chart_id.chars().count() > 128 {
        return Err("Choose a chart.".into());
    }
    if input.period_id.trim().is_empty() || input.period_id.chars().count() > 128 {
        return Err("Choose a period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Use a valid entry date (YYYY-MM-DD).".into());
    }
    let currency = input.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    let base = base_currency.trim().to_uppercase();
    let same_book = currency.eq_ignore_ascii_case(&base);
    match &input.fx_rate {
        Some(rate) if !rate.trim().is_empty() => {
            if parse_fx_micros(rate).is_none() {
                return Err(
                    "Exchange rate must be a positive number with at most six decimal places."
                        .into(),
                );
            }
        }
        _ => {
            if !same_book {
                return Err(format!(
                    "Enter the exchange rate to {base} for {}.",
                    currency.to_uppercase()
                ));
            }
        }
    }
    if input.memo.chars().count() > 2000 {
        return Err("Memo must be at most 2,000 characters.".into());
    }
    if !(2..=500).contains(&input.lines.len()) {
        return Err("A journal needs at least two lines.".into());
    }
    for (index, line) in input.lines.iter().enumerate() {
        if line.account_id.trim().is_empty() || line.account_id.chars().count() > 128 {
            return Err(format!("Line {}: choose an account.", index + 1));
        }
        if line.description.chars().count() > 500 {
            return Err(format!("Line {}: description is too long.", index + 1));
        }
        if line.debit_minor < 0
            || line.credit_minor < 0
            || (line.debit_minor > 0) == (line.credit_minor > 0)
        {
            return Err(format!(
                "Line {}: enter exactly one of debit or credit.",
                index + 1
            ));
        }
        if line.debit_minor > MAX_MINOR || line.credit_minor > MAX_MINOR {
            return Err("A journal amount is too large.".into());
        }
    }
    let (debit, credit) =
        draft_totals(&input.lines).ok_or_else(|| "A journal total is too large.".to_owned())?;
    if debit > MAX_MINOR || credit > MAX_MINOR {
        return Err("A journal total is too large.".into());
    }
    if debit == 0 || debit != credit {
        return Err("Debits and credits must balance.".into());
    }
    Ok(())
}

fn journal_lines_json(input: &JournalDraftInput) -> Vec<Value> {
    input
        .lines
        .iter()
        .map(|line| {
            let mut row = serde_json::json!({
                "accountId": line.account_id.trim(),
                "debit": minor_text(line.debit_minor),
                "credit": minor_text(line.credit_minor),
            });
            let description = line.description.trim();
            if !description.is_empty() {
                row["description"] = Value::String(description.to_owned());
            }
            row
        })
        .collect()
}

pub fn journal_body(input: &JournalDraftInput, base_currency: &str) -> Result<String, String> {
    validate_journal(input, base_currency)?;
    let currency = input.currency.trim().to_uppercase();
    let base = base_currency.trim().to_uppercase();
    let mut body = serde_json::json!({
        "chartId": input.chart_id.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "currency": currency,
        "memo": input.memo.trim(),
        "lines": journal_lines_json(input),
    });
    if currency != base {
        if let Some(rate) = &input.fx_rate {
            if let Some(micros) = parse_fx_micros(rate) {
                body["fxRate"] = Value::String(fx_text(micros));
            }
        }
    }
    Ok(body.to_string())
}

pub fn create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-journal-create", &[nonce]))
}

fn chart_of(row: &Value) -> Option<ChartRef> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(ChartRef {
        id,
        name: req_text(row, "name")?,
        base_currency: req_text(row, "base_currency")?,
        status: req_text(row, "status")?,
    })
}

fn period_of(row: &Value) -> Option<PeriodRef> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(PeriodRef {
        id,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date")?,
        end_date: req_text(row, "end_date")?,
        state: req_text(row, "state")?,
    })
}

fn account_of(row: &Value) -> Option<AccountRef> {
    let id = req_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    let currency = match row.get("currency") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) | None => None,
        Some(_) => return None,
    };
    Some(AccountRef {
        id,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        status: req_text(row, "status")?,
        currency,
    })
}

fn created_of(data: &Value) -> Result<CreatedJournal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created journal".into());
    let text = |key: &str| -> Result<String, FinanceError> {
        req_text(data, key)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)
    };
    let debit_minor = parse_minor(&text("debit")?).ok_or_else(malformed)?;
    let credit_minor = parse_minor(&text("credit")?).ok_or_else(malformed)?;
    let base_currency = text("baseCurrency")?;
    if debit_minor == 0 || debit_minor != credit_minor {
        return Err(malformed());
    }
    if base_currency.len() != 3 || !base_currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(malformed());
    }
    Ok(CreatedJournal {
        id: text("id")?,
        number: text("number")?,
        status: text("status")?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        debit_minor,
        credit_minor,
        base_currency,
    })
}

fn edited_of(data: &Value, id: &str, expected_version: i64) -> Result<EditedJournal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed edited journal".into());
    let edited = EditedJournal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 2)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if edited.id != id || edited.status != "draft" || edited.version != wanted {
        return Err(malformed());
    }
    Ok(edited)
}

fn opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
        Some(Value::String(_)) => Some(None),
        Some(_) => None,
    }
}

fn bank_txn_of(row: &Value) -> Option<BankTransaction> {
    let id = req_text(row, "id").filter(|value| !value.is_empty())?;
    let version = req_minor(row, "version").filter(|value| *value >= 1)?;
    Some(BankTransaction {
        id,
        external_id: req_text(row, "external_id")?,
        description: opt_str(row, "description")?,
        transaction_date: req_text(row, "transaction_date")?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        match_status: req_text(row, "match_status").filter(|value| !value.is_empty())?,
        matched_type: opt_text(row, "matched_type")?,
        matched_id: opt_text(row, "matched_id")?,
        version,
        bank_account: opt_str(row, "bank_account")?,
        statement_number: opt_str(row, "statement_number")?,
    })
}

fn payment_candidate_of(row: &Value) -> Result<PaymentCandidate, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment candidate".into());
    let text = |key: &str| -> Result<String, FinanceError> {
        req_text(row, key)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)
    };
    let amount_minor = req_minor(row, "amount_minor")
        .filter(|value| *value > 0)
        .ok_or_else(malformed)?;
    let withheld_minor = match row.get("withheld_minor") {
        None | Some(Value::Null) => 0,
        Some(Value::Number(_)) => req_minor(row, "withheld_minor")
            .filter(|value| *value >= 0 && *value < amount_minor)
            .ok_or_else(malformed)?,
        Some(_) => return Err(malformed()),
    };
    let bank_account = match row.get("bank_account") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(Value::String(_)) => None,
        Some(_) => return Err(malformed()),
    };
    Ok(PaymentCandidate {
        id: text("id")?,
        number: text("payment_number")?,
        kind: text("kind")?,
        status: text("status")?,
        payment_date: text("payment_date")?,
        amount_minor,
        withheld_minor,
        currency: text("currency")?,
        bank_account,
    })
}

fn bank_match_of(data: &Value, id: &str) -> Result<BankMatch, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed bank match".into());
    let raw = data
        .get("selectedTransaction")
        .filter(|v| !v.is_null())
        .ok_or_else(malformed)?;
    let selected = bank_txn_of(raw).ok_or_else(malformed)?;
    if selected.id != id {
        return Err(malformed());
    }
    let payments = rows_of(data, "payments", "payment candidate")?
        .iter()
        .map(payment_candidate_of)
        .collect::<Result<Vec<PaymentCandidate>, FinanceError>>()?;
    Ok(BankMatch {
        selected,
        payments,
        access: Access::none(),
    })
}

fn reconciled_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    matched_id: &str,
) -> Result<Reconciled, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed reconciled result".into());
    let text = |key: &str| -> Result<String, FinanceError> {
        req_text(data, key)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)
    };
    let reconciled = Reconciled {
        id: text("id")?,
        status: text("status")?,
        version: req_minor(data, "version").ok_or_else(malformed)?,
        matched_type: text("matchedType")?,
        matched_id: text("matchedId")?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if reconciled.id != id
        || reconciled.status != "matched"
        || reconciled.version != wanted
        || reconciled.matched_type != "payment"
        || reconciled.matched_id != matched_id
    {
        return Err(malformed());
    }
    Ok(reconciled)
}

pub fn validate_reconcile(
    expected_version: i64,
    matched_id: &str,
    proof: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the bank row, then reconcile it again.".into());
    }
    if matched_id.trim().is_empty() {
        return Err("Choose a released payment to match.".into());
    }
    if proof.trim().is_empty() {
        return Err("Add review evidence for this match.".into());
    }
    Ok(())
}

pub fn reconcile_body(
    expected_version: i64,
    matched_id: &str,
    proof: &str,
) -> Result<String, String> {
    validate_reconcile(expected_version, matched_id, proof)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "matchedType": "payment",
        "matchedId": matched_id.trim(),
        "proof": proof.trim(),
    })
    .to_string())
}

pub fn reconcile_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-bank-reconcile", &[nonce]))
}

fn payment_of(row: &Value) -> Option<Payment> {
    let id = req_text(row, "id").filter(|value| !value.is_empty())?;
    let amount_minor = req_minor(row, "amount_minor").filter(|value| *value > 0)?;
    let outstanding_minor = req_minor(row, "outstanding_minor")
        .filter(|value| *value >= 0 && *value <= amount_minor)?;
    Some(Payment {
        id,
        number: opt_str(row, "payment_number")?,
        kind: req_text(row, "kind").filter(|value| !value.is_empty())?,
        counterparty: opt_text(row, "party_name")?.unwrap_or_default(),
        payment_date: req_text(row, "payment_date").filter(|value| !value.is_empty())?,
        amount_minor,
        outstanding_minor,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
    })
}

fn allocation_of(row: &Value) -> Option<PaymentAllocation> {
    Some(PaymentAllocation {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_id: req_text(row, "invoice_id").filter(|value| !value.is_empty())?,
        invoice_number: opt_str(row, "invoice_number")?,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value > 0)?,
        created_at: req_minor(row, "created_at").filter(|value| *value >= 0)?,
    })
}

fn payment_detail_of(data: &Value, id: &str) -> Result<PaymentDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment workspace".into());
    let raw = data
        .get("payment")
        .filter(|value| !value.is_null())
        .ok_or_else(malformed)?;
    let payment = payment_of(raw).ok_or_else(malformed)?;
    if payment.id != id {
        return Err(malformed());
    }
    let withheld_minor = match raw.get("withheld_minor") {
        None | Some(Value::Null) => 0,
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|amount| *amount >= 0 && *amount < payment.amount_minor)
            .ok_or_else(malformed)?,
        Some(_) => return Err(malformed()),
    };
    let allocations = rows_of(data, "allocations", "payment allocation")?
        .iter()
        .map(|row| allocation_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<PaymentAllocation>, FinanceError>>()?;
    Ok(PaymentDetail {
        payment,
        withheld_minor,
        bank_account: opt_text(raw, "bank_account").ok_or_else(malformed)?,
        journal_id: opt_text(raw, "journal_id").ok_or_else(malformed)?,
        party_id: opt_text(raw, "party_id").ok_or_else(malformed)?,
        party_code: opt_text(raw, "party_code").ok_or_else(malformed)?,
        settlement_invoice_id: opt_text(raw, "settlement_invoice_id").ok_or_else(malformed)?,
        version: req_minor(raw, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        created_by: req_text(raw, "created_by")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        approved_by: opt_text(raw, "approved_by").ok_or_else(malformed)?,
        released_by: opt_text(raw, "released_by").ok_or_else(malformed)?,
        allocations,
        access: Access::none(),
        current_user_id: None,
    })
}

fn decided_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
) -> Result<DecidedPayment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment decision".into());
    let decided = DecidedPayment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        bank_evidence_required: match data.get("bankEvidenceRequired") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err(malformed()),
        },
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    if want_status == "released" && !decided.bank_evidence_required {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_decision(expected_version: i64, proof: &str, approve: bool) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the payment, then decide it again.".into());
    }
    if proof.trim().is_empty() {
        return Err(if approve {
            "Payment approval evidence is required.".into()
        } else {
            "Payment release evidence is required.".into()
        });
    }
    Ok(())
}

pub fn decision_body(expected_version: i64, proof: &str, approve: bool) -> Result<String, String> {
    validate_decision(expected_version, proof, approve)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "proof": proof.trim(),
    })
    .to_string())
}

pub fn payment_decision_key(approve: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if approve {
            "finance-payment-approve"
        } else {
            "finance-payment-release"
        },
        &[nonce],
    ))
}

fn refund_of(row: &Value) -> Option<Refund> {
    let id = req_text(row, "id").filter(|value| !value.is_empty())?;
    let version = req_minor(row, "version").filter(|value| *value >= 1)?;
    let amount_minor = req_minor(row, "amount_minor").filter(|value| *value > 0)?;
    let outstanding_minor = req_minor(row, "outstanding_minor")
        .filter(|value| *value >= 0 && *value <= amount_minor)?;
    let direction = req_text(row, "direction")?;
    if !matches!(direction.as_str(), "incoming" | "outgoing") {
        return None;
    }
    Some(Refund {
        id,
        number: opt_text(row, "return_number")?.unwrap_or_default(),
        counterparty: req_text(row, "party_name").filter(|value| !value.is_empty())?,
        amount_minor,
        outstanding_minor,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
        direction,
        version,
        beneficiary_name: opt_text(row, "beneficiary_name")?,
        beneficiary_account: opt_text(row, "beneficiary_account")?,
    })
}

fn instruction_of(row: &Value) -> Option<RefundInstruction> {
    Some(RefundInstruction {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value > 0)?,
        planned_date: req_text(row, "planned_date").filter(|value| !value.is_empty())?,
        bank_account: req_text(row, "bank_account")?,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn refund_detail_of(data: &Value, id: &str) -> Result<RefundDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed refund workspace".into());
    let raw = data
        .get("owner")
        .filter(|value| !value.is_null())
        .ok_or_else(malformed)?;
    let refund = refund_of(raw).ok_or_else(malformed)?;
    if refund.id != id {
        return Err(malformed());
    }
    let instructions = rows_of(data, "instructions", "refund instruction")?
        .iter()
        .map(|row| instruction_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<RefundInstruction>, FinanceError>>()?;
    let flag = |key: &str| -> Result<bool, FinanceError> {
        data.get(key).and_then(Value::as_bool).ok_or_else(malformed)
    };
    Ok(RefundDetail {
        refund,
        instructions,
        can_approve: flag("canApprove")?,
        can_pay: flag("canPay")?,
        can_review_exception: flag("canReviewException")?,
        access: Access::none(),
    })
}

fn refund_account_of(row: &Value) -> Option<RefundAccountRef> {
    Some(RefundAccountRef {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        code: opt_str(row, "code")?,
        name: opt_str(row, "name")?,
        category: opt_text(row, "category")?,
    })
}

fn refund_payout_context_of(data: &Value, id: &str) -> Result<RefundPayoutContext, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed refund workspace".into());
    let raw = data
        .get("owner")
        .filter(|value| !value.is_null())
        .ok_or_else(malformed)?;
    let refund = refund_of(raw).ok_or_else(malformed)?;
    if refund.id != id {
        return Err(malformed());
    }
    let return_date = match opt_text(raw, "return_date").ok_or_else(malformed)? {
        None => None,
        Some(date) if valid_date(&date) => Some(date),
        Some(_) => return Err(malformed()),
    };
    let accounts = rows_of(data, "accounts", "refund cash account")?
        .iter()
        .map(|row| refund_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<RefundAccountRef>, FinanceError>>()?;
    let fx_accounts = rows_of(data, "fxAccounts", "refund fx account")?
        .iter()
        .map(|row| refund_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<RefundAccountRef>, FinanceError>>()?;
    let can_pay = data
        .get("canPay")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    Ok(RefundPayoutContext {
        refund_id: refund.id,
        status: refund.status,
        version: refund.version,
        outstanding_minor: refund.outstanding_minor,
        currency: refund.currency,
        return_date,
        can_pay,
        accounts,
        fx_accounts,
        access: Access::none(),
    })
}

fn prepared_refund_instruction_of(
    data: &Value,
    obligation_id: &str,
) -> Result<PreparedRefundInstruction, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared refund instruction".into());
    let prepared = PreparedRefundInstruction {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        obligation_id: req_text(data, "obligationId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if prepared.obligation_id != obligation_id || prepared.status != "prepared" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn refund_confirm_context_of(data: &Value, id: &str) -> Result<RefundConfirmContext, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed refund workspace".into());
    let raw = data
        .get("owner")
        .filter(|value| !value.is_null())
        .ok_or_else(malformed)?;
    let refund = refund_of(raw).ok_or_else(malformed)?;
    if refund.id != id {
        return Err(malformed());
    }
    let bank = rows_of(data, "bank", "refund bank transaction")?
        .iter()
        .map(|row| bank_txn_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BankTransaction>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "refund period")?
        .iter()
        .map(|row| book_period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookPeriod>, FinanceError>>()?;
    Ok(RefundConfirmContext {
        refund_id: refund.id,
        bank,
        periods,
        access: Access::none(),
    })
}

fn refund_export_of(data: &Value, wanted_rows: usize) -> Result<RefundExport, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed refund export".into());
    let exported = RefundExport {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        format: req_text(data, "format")
            .filter(|value| value == "csv")
            .ok_or_else(malformed)?,
        content: req_text(data, "content")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        sha256: req_text(data, "sha256")
            .filter(|value| {
                value.len() == 64
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or_else(malformed)?,
        rows: req_minor(data, "rows")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        confirmation_required: data
            .get("confirmationRequired")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
    };
    if !exported.confirmation_required || exported.rows as usize != wanted_rows {
        return Err(malformed());
    }
    Ok(exported)
}

fn confirmed_refund_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    bank_transaction_id: &str,
) -> Result<ConfirmedRefund, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed confirmed refund".into());
    let confirmed = ConfirmedRefund {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        payment_id: req_text(data, "paymentId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        journal_id: req_text(data, "journalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        fx_journal_id: opt_text(data, "fxJournalId").ok_or_else(malformed)?,
        base_carrying_minor: req_minor(data, "baseCarryingMinor").ok_or_else(malformed)?,
        cash_base_minor: req_minor(data, "cashBaseMinor").ok_or_else(malformed)?,
        realized_fx_minor: req_minor(data, "realizedFxMinor").ok_or_else(malformed)?,
        bank_transaction_id: req_text(data, "bankTransactionId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if confirmed.id != id
        || confirmed.status != "confirmed"
        || confirmed.version != wanted
        || confirmed.bank_transaction_id != bank_transaction_id
    {
        return Err(malformed());
    }
    Ok(confirmed)
}

fn excepted_refund_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    outcome: &str,
) -> Result<ExceptedRefund, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed refund exception".into());
    let excepted = ExceptedRefund {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if excepted.id != id || excepted.status != outcome || excepted.version != wanted {
        return Err(malformed());
    }
    Ok(excepted)
}

fn book_rule_of(row: &Value) -> Option<BookRule> {
    let id = req_text(row, "id").filter(|value| !value.is_empty())?;
    let primary_chart_id = req_text(row, "primary_chart_id").filter(|value| !value.is_empty())?;
    let secondary_chart_id =
        req_text(row, "secondary_chart_id").filter(|value| !value.is_empty())?;
    if primary_chart_id == secondary_chart_id {
        return None;
    }
    let effective_date = req_text(row, "effective_date").filter(|value| valid_date(value))?;
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "approved" | "rejected") {
        return None;
    }
    Some(BookRule {
        id,
        primary_chart_id,
        secondary_chart_id,
        primary_name: req_text(row, "primary_name").filter(|value| !value.is_empty())?,
        secondary_name: req_text(row, "secondary_name").filter(|value| !value.is_empty())?,
        effective_date,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn book_mapping_of(row: &Value) -> Option<BookMapping> {
    let rule_id = req_text(row, "rule_id").filter(|value| !value.is_empty())?;
    let primary_account_id =
        req_text(row, "primary_account_id").filter(|value| !value.is_empty())?;
    let secondary_account_id =
        req_text(row, "secondary_account_id").filter(|value| !value.is_empty())?;
    if primary_account_id == secondary_account_id {
        return None;
    }
    Some(BookMapping {
        rule_id,
        primary_account_id,
        secondary_account_id,
    })
}

fn dimension_definition_of(row: &Value) -> Option<DimensionDefinition> {
    let id = req_text(row, "id").filter(|value| !value.is_empty())?;
    let code = req_text(row, "code")?;
    let mut chars = code.chars();
    let valid_code = matches!(chars.next(), Some(first) if first.is_ascii_lowercase())
        && code.len() <= 40
        && code
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_');
    if !valid_code {
        return None;
    }
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "active" | "inactive") {
        return None;
    }
    let required = match row.get("required").and_then(Value::as_i64) {
        Some(0) => false,
        Some(1) => true,
        _ => return None,
    };
    Some(DimensionDefinition {
        id,
        code,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        required,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn dimension_value_of(row: &Value) -> Option<DimensionValue> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "active" | "inactive") {
        return None;
    }
    Some(DimensionValue {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        dimension_id: req_text(row, "dimension_id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn book_chart_of(row: &Value) -> Option<BookChart> {
    let base_currency = req_text(row, "base_currency")?;
    if base_currency.len() != 3 || !base_currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    Some(BookChart {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        base_currency,
    })
}

fn book_account_of(row: &Value) -> Option<BookAccount> {
    Some(BookAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
    })
}

fn book_period_of(row: &Value) -> Option<BookPeriod> {
    let start_date = req_text(row, "start_date").filter(|value| valid_date(value))?;
    let end_date = req_text(row, "end_date").filter(|value| valid_date(value))?;
    if start_date > end_date {
        return None;
    }
    Some(BookPeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        start_date,
        end_date,
    })
}

fn book_workspace_of(data: &Value, access: Access) -> Result<BookWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book workspace".into());
    let rules = rows_of(data, "rules", "book rule")?
        .iter()
        .map(|row| book_rule_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookRule>, FinanceError>>()?;
    let mappings = rows_of(data, "mappings", "book mapping")?
        .iter()
        .map(|row| book_mapping_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookMapping>, FinanceError>>()?;
    if mappings
        .iter()
        .any(|mapping| !rules.iter().any(|rule| rule.id == mapping.rule_id))
    {
        return Err(malformed());
    }
    let definitions = rows_of(data, "definitions", "dimension definition")?
        .iter()
        .map(|row| dimension_definition_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<DimensionDefinition>, FinanceError>>()?;
    let values = rows_of(data, "values", "dimension value")?
        .iter()
        .map(|row| dimension_value_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<DimensionValue>, FinanceError>>()?;
    if values
        .iter()
        .any(|value| !definitions.iter().any(|item| item.id == value.dimension_id))
    {
        return Err(malformed());
    }
    let charts = rows_of(data, "charts", "book chart")?
        .iter()
        .map(|row| book_chart_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookChart>, FinanceError>>()?;
    let accounts = rows_of(data, "accounts", "book account")?
        .iter()
        .map(|row| book_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookAccount>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "book period")?
        .iter()
        .map(|row| book_period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<BookPeriod>, FinanceError>>()?;
    Ok(BookWorkspace {
        rules,
        mappings,
        definitions,
        values,
        charts,
        accounts,
        periods,
        access,
    })
}

fn approved_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ApprovedRefund, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed approved refund".into());
    let approved = ApprovedRefund {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if approved.id != id || approved.status != "approved" || approved.version != wanted {
        return Err(malformed());
    }
    Ok(approved)
}

pub fn validate_approve(
    expected_version: i64,
    reason: &str,
    beneficiary_name: &str,
    beneficiary_account: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the refund, then approve it again.".into());
    }
    if !(3..=1000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give an approval reason of at least 3 characters (at most 1,000).".into());
    }
    if !(2..=160).contains(&beneficiary_name.trim().encode_utf16().count()) {
        return Err("Enter the beneficiary name (2 to 160 characters).".into());
    }
    if !(3..=160).contains(&beneficiary_account.trim().encode_utf16().count()) {
        return Err("Enter the beneficiary account (3 to 160 characters).".into());
    }
    Ok(())
}

pub fn approve_body(
    expected_version: i64,
    reason: &str,
    beneficiary_name: &str,
    beneficiary_account: &str,
) -> Result<String, String> {
    validate_approve(
        expected_version,
        reason,
        beneficiary_name,
        beneficiary_account,
    )?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
        "beneficiaryName": beneficiary_name.trim(),
        "beneficiaryAccount": beneficiary_account.trim(),
    })
    .to_string())
}

pub fn approve_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-refund-approve", &[nonce]))
}

fn valid_refund_decimal(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.is_none_or(|fraction| {
            (1..=2).contains(&fraction.chars().count())
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn validate_refund_instruction(input: &RefundInstructionInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the refund, then prepare the payout again.".into());
    }
    let amount = input.amount.trim();
    if !valid_refund_decimal(amount) {
        return Err("Enter the payout amount with at most two decimal places.".into());
    }
    if parse_minor(amount).is_none_or(|minor| minor <= 0) {
        return Err("Enter a positive payout amount.".into());
    }
    if !valid_date(input.planned_date.trim()) {
        return Err("Use a valid planned date (YYYY-MM-DD).".into());
    }
    if !(1..=160).contains(&input.cash_account_id.trim().encode_utf16().count()) {
        return Err("Choose the cash account for this payout.".into());
    }
    if input
        .fx_gain_account_id
        .as_ref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err("Choose an FX gain account, or leave it empty.".into());
    }
    if input
        .fx_loss_account_id
        .as_ref()
        .is_some_and(|value| value.trim().is_empty())
    {
        return Err("Choose an FX loss account, or leave it empty.".into());
    }
    Ok(())
}

pub fn refund_instruction_body(input: &RefundInstructionInput) -> Result<String, String> {
    validate_refund_instruction(input)?;
    let cash_account_id = input.cash_account_id.trim();
    let mut value = serde_json::json!({
        "expectedVersion": input.expected_version,
        "amount": input.amount.trim(),
        "plannedDate": input.planned_date.trim(),
        "bankAccount": cash_account_id,
        "cashAccountId": cash_account_id,
    });
    if let Some(gain) = &input.fx_gain_account_id {
        value["fxGainAccountId"] = serde_json::json!(gain.trim());
    }
    if let Some(loss) = &input.fx_loss_account_id {
        value["fxLossAccountId"] = serde_json::json!(loss.trim());
    }
    Ok(value.to_string())
}

pub fn refund_instruction_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-refund-prepare", &[nonce]))
}

pub fn validate_refund_export(items: &[RefundExportItem]) -> Result<(), String> {
    if items.is_empty() || items.len() > 100 {
        return Err("Choose at least one prepared instruction to export.".into());
    }
    for item in items {
        if item.id.trim().is_empty() {
            return Err("Refresh the refund, then export the payout again.".into());
        }
        if !(1..=9_007_199_254_740_990).contains(&item.expected_version) {
            return Err("Refresh the refund, then export the payout again.".into());
        }
    }
    Ok(())
}

pub fn refund_export_body(items: &[RefundExportItem]) -> Result<String, String> {
    validate_refund_export(items)?;
    Ok(serde_json::json!({
        "instructions": items
            .iter()
            .map(|item| serde_json::json!({
                "id": item.id.trim(),
                "expectedVersion": item.expected_version,
            }))
            .collect::<Vec<_>>(),
    })
    .to_string())
}

pub fn refund_export_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-refund-export", &[nonce]))
}

pub fn validate_refund_confirm(
    expected_version: i64,
    bank_transaction_id: &str,
    bank_version: i64,
    period_id: &str,
    bank_reference: &str,
    evidence: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the instruction, then confirm it again.".into());
    }
    if bank_transaction_id.trim().is_empty() {
        return Err("Choose the bank transaction that pays this instruction.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&bank_version) {
        return Err("Refresh the bank transaction, then confirm again.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose the open period for this confirmation.".into());
    }
    if !(2..=160).contains(&bank_reference.trim().encode_utf16().count()) {
        return Err("Enter the bank reference (2 to 160 characters).".into());
    }
    if !(3..=1000).contains(&evidence.trim().encode_utf16().count()) {
        return Err("Give confirmation evidence of at least 3 characters (at most 1,000).".into());
    }
    Ok(())
}

pub fn refund_confirm_body(
    expected_version: i64,
    bank_transaction_id: &str,
    bank_version: i64,
    period_id: &str,
    bank_reference: &str,
    evidence: &str,
) -> Result<String, String> {
    validate_refund_confirm(
        expected_version,
        bank_transaction_id,
        bank_version,
        period_id,
        bank_reference,
        evidence,
    )?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "bankTransactionId": bank_transaction_id.trim(),
        "bankVersion": bank_version,
        "periodId": period_id.trim(),
        "bankReference": bank_reference.trim(),
        "evidence": evidence.trim(),
    })
    .to_string())
}

pub fn refund_confirm_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-refund-confirm", &[nonce]))
}

pub fn validate_refund_exception(
    expected_version: i64,
    outcome: &str,
    evidence: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the instruction, then record the exception again.".into());
    }
    if !matches!(outcome.trim(), "unknown" | "failed" | "cancelled") {
        return Err("Choose unknown, failed or cancelled.".into());
    }
    if !(3..=1000).contains(&evidence.trim().encode_utf16().count()) {
        return Err("Give exception evidence of at least 3 characters (at most 1,000).".into());
    }
    Ok(())
}

pub fn refund_exception_body(
    expected_version: i64,
    outcome: &str,
    evidence: &str,
) -> Result<String, String> {
    validate_refund_exception(expected_version, outcome, evidence)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "outcome": outcome.trim(),
        "evidence": evidence.trim(),
    })
    .to_string())
}

pub fn refund_exception_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-refund-exception", &[nonce]))
}

fn prepared_book_of(data: &Value) -> Result<PreparedBookRule, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared book rule".into());
    let rows = data
        .get("opening")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut opening = Vec::with_capacity(rows.len());
    for row in rows {
        opening.push(BookOpeningRow {
            account_id: req_text(row, "accountId")
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?,
            dimensions: req_text(row, "dimensions").ok_or_else(malformed)?,
            minor: req_minor(row, "minor").ok_or_else(malformed)?,
        });
    }
    let prepared = PreparedBookRule {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        opening_hash: req_text(data, "openingHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        opening,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_book_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    approve: bool,
) -> Result<DecidedBookRule, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book rule decision".into());
    let decided = DecidedBookRule {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if approve { "approved" } else { "rejected" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_book_prepare(input: &BookRulePrepareInput) -> Result<(), String> {
    let bad = || "Review the book rule details.".to_owned();
    if input.primary_chart_id.encode_utf16().count() < 1
        || input.secondary_chart_id.encode_utf16().count() < 1
        || input.opening_period_id.encode_utf16().count() < 1
        || !valid_date(&input.effective_date)
        || !(2..=2000).contains(&input.mappings.len())
        || !(3..=2000).contains(&input.reason.trim().encode_utf16().count())
    {
        return Err(bad());
    }
    let mut primaries: Vec<&str> = Vec::with_capacity(input.mappings.len());
    let mut secondaries: Vec<&str> = Vec::with_capacity(input.mappings.len());
    for mapping in &input.mappings {
        if mapping.primary_account_id.encode_utf16().count() < 1
            || mapping.secondary_account_id.encode_utf16().count() < 1
            || primaries.contains(&mapping.primary_account_id.as_str())
            || secondaries.contains(&mapping.secondary_account_id.as_str())
        {
            return Err(bad());
        }
        primaries.push(&mapping.primary_account_id);
        secondaries.push(&mapping.secondary_account_id);
    }
    Ok(())
}

pub fn book_prepare_body(input: &BookRulePrepareInput) -> Result<String, String> {
    validate_book_prepare(input)?;
    Ok(serde_json::json!({
        "primaryChartId": input.primary_chart_id,
        "secondaryChartId": input.secondary_chart_id,
        "effectiveDate": input.effective_date,
        "openingPeriodId": input.opening_period_id,
        "reason": input.reason.trim(),
        "mappings": input
            .mappings
            .iter()
            .map(|mapping| serde_json::json!({
                "primaryAccountId": mapping.primary_account_id,
                "secondaryAccountId": mapping.secondary_account_id,
            }))
            .collect::<Vec<_>>(),
    })
    .to_string())
}

pub fn book_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-book-prepare", &[nonce]))
}

pub fn validate_book_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the book rule, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn book_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_book_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn book_decision_key(approve: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if approve {
            "finance-book-approve"
        } else {
            "finance-book-reject"
        },
        &[nonce],
    ))
}

fn created_dimension_of(data: &Value) -> Result<CreatedDimension, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created dimension".into());
    let created = CreatedDimension {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if created.status != "active" || created.version != 1 {
        return Err(malformed());
    }
    Ok(created)
}

fn valid_dimension_code(code: &str) -> bool {
    let mut chars = code.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase())
        && code.chars().count() <= 40
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

pub fn validate_dimension(input: &DimensionCreateInput) -> Result<(), String> {
    if !valid_dimension_code(&input.code) {
        return Err(
            "Use a dimension code starting with a lowercase letter, then lowercase letters, digits, or underscores (at most 40 characters)."
                .into(),
        );
    }
    if !(1..=160).contains(&input.name.trim().encode_utf16().count()) {
        return Err("Give the dimension a name of at most 160 characters.".into());
    }
    if !(1..=1000).contains(&input.values.len()) {
        return Err("Add at least one dimension value (at most 1,000).".into());
    }
    let mut seen: Vec<&str> = Vec::with_capacity(input.values.len());
    for value in &input.values {
        let code = value.code.trim();
        if !(1..=160).contains(&code.encode_utf16().count()) {
            return Err("Each dimension value needs a code of at most 160 characters.".into());
        }
        if !(1..=160).contains(&value.name.trim().encode_utf16().count()) {
            return Err("Each dimension value needs a name of at most 160 characters.".into());
        }
        if seen.contains(&code) {
            return Err("Dimension value codes must be unique.".into());
        }
        seen.push(code);
    }
    Ok(())
}

pub fn dimension_body(input: &DimensionCreateInput) -> Result<String, String> {
    validate_dimension(input)?;
    Ok(serde_json::json!({
        "code": input.code,
        "name": input.name.trim(),
        "required": input.required,
        "values": input
            .values
            .iter()
            .map(|value| serde_json::json!({
                "code": value.code.trim(),
                "name": value.name.trim(),
            }))
            .collect::<Vec<_>>(),
    })
    .to_string())
}

pub fn dimension_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-dimension-create", &[nonce]))
}

fn due_draft_of(row: &Value) -> Option<DueDraft> {
    let kind = req_text(row, "kind")?;
    if !matches!(
        kind.as_str(),
        "billing" | "recognition" | "asset_depreciation" | "instrument_payment"
    ) {
        return None;
    }
    let run_on = req_text(row, "run_on").filter(|value| valid_date(value))?;
    Some(DueDraft {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        kind,
        source_id: req_text(row, "source_id").filter(|value| !value.is_empty())?,
        run_on,
        status: req_text(row, "status").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        reason: opt_str(row, "reason")?,
    })
}

fn scheduled_due_of(data: &Value) -> Result<ScheduledDueDraft, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed scheduled due draft".into());
    let scheduled = ScheduledDueDraft {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if scheduled.status != "scheduled" || scheduled.version != 1 {
        return Err(malformed());
    }
    Ok(scheduled)
}

fn decided_due_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    retry: bool,
) -> Result<DecidedDueDraft, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed due draft decision".into());
    let decided = DecidedDueDraft {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if retry { "scheduled" } else { "cancelled" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_due_schedule(input: &DueDraftScheduleInput) -> Result<(), String> {
    if !matches!(
        input.kind.as_str(),
        "billing" | "recognition" | "asset_depreciation" | "instrument_payment"
    ) {
        return Err("Choose a supported draft workflow.".into());
    }
    if input.source_id.trim().is_empty() {
        return Err("Choose a draft source.".into());
    }
    if !valid_date(&input.run_on) {
        return Err("Choose a valid run date.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("State the draft reason.".into());
    }
    let payload: Value = serde_json::from_str(&input.input_json)
        .map_err(|_| "The draft input must be valid JSON.".to_owned())?;
    if !payload.is_object() {
        return Err("The draft input must be valid JSON.".into());
    }
    if input.kind == "recognition" {
        let bound = payload
            .get("billingRunId")
            .and_then(Value::as_str)
            .unwrap_or("");
        if bound != input.source_id.trim() {
            return Err("Recognition must use the selected billing run.".into());
        }
    }
    if let Some(expected) = payload.get("expectedVersion") {
        let valid = match expected {
            Value::Null => true,
            Value::Number(_) => expected.as_i64().is_some_and(|value| value > 0),
            _ => false,
        };
        if !valid {
            return Err("Choose the current source version.".into());
        }
    }
    Ok(())
}

pub fn due_schedule_body(input: &DueDraftScheduleInput) -> Result<String, String> {
    validate_due_schedule(input)?;
    let payload: Value = serde_json::from_str(&input.input_json)
        .map_err(|_| "The draft input must be valid JSON.".to_owned())?;
    Ok(serde_json::json!({
        "kind": input.kind,
        "sourceId": input.source_id.trim(),
        "runOn": input.run_on,
        "input": payload,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn due_schedule_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-due-schedule", &[nonce]))
}

pub fn validate_due_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the due draft, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn due_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_due_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn due_decision_key(retry: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if retry {
            "finance-due-retry"
        } else {
            "finance-due-cancel"
        },
        &[nonce],
    ))
}

fn book_adjustment_of(row: &Value) -> Option<BookAdjustment> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "reversed"
    ) {
        return None;
    }
    Some(BookAdjustment {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        primary_journal_id: req_text(row, "primary_journal_id")
            .filter(|value| !value.is_empty())?,
        source_version: req_minor(row, "source_version").filter(|value| *value >= 1)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        journal_id: opt_text(row, "journal_id")?,
        reversal_journal_id: opt_text(row, "reversal_journal_id")?,
        reason: req_text(row, "reason").filter(|value| !value.is_empty())?,
        source_hash: req_text(row, "source_hash").filter(|value| !value.is_empty())?,
    })
}

fn prepared_adjustment_of(data: &Value) -> Result<PreparedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared book adjustment".into());
    let prepared = PreparedBookAdjustment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        source_hash: req_text(data, "sourceHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_adjustment_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    post: bool,
) -> Result<DecidedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book adjustment decision".into());
    let journal_id = opt_text(data, "journalId").ok_or_else(malformed)?;
    let decided = DecidedBookAdjustment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if post { "posted" } else { "rejected" };
    let journal_ok = if post {
        decided.journal_id.is_some()
    } else {
        decided.journal_id.is_none()
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted || !journal_ok
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn reversed_adjustment_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book adjustment reversal".into());
    let reversed = ReversedBookAdjustment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        reversal_journal_id: req_text(data, "reversalJournalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if reversed.id != id || reversed.status != "reversed" || reversed.version != wanted {
        return Err(malformed());
    }
    Ok(reversed)
}

fn id_in_range(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.encode_utf16().count())
}

pub fn validate_book_adjustment_prepare(input: &BookAdjustmentPrepareInput) -> Result<(), String> {
    let bad = || "Review the book adjustment details.".to_owned();
    if !id_in_range(&input.chart_id, 1, 128)
        || !id_in_range(&input.period_id, 1, 128)
        || input.primary_journal_id.trim().is_empty()
        || !valid_date(&input.entry_date)
        || !(2..=500).contains(&input.lines.len())
        || !(3..=2000).contains(&input.reason.trim().encode_utf16().count())
    {
        return Err(bad());
    }
    let mut debit_total: i64 = 0;
    let mut credit_total: i64 = 0;
    let mut has_debit = false;
    let mut has_credit = false;
    for line in &input.lines {
        let description_too_long = line
            .description
            .as_ref()
            .is_some_and(|value| value.encode_utf16().count() > 500);
        if !id_in_range(&line.account_id, 1, 128)
            || description_too_long
            || line.debit_minor < 0
            || line.credit_minor < 0
            || (line.debit_minor > 0) == (line.credit_minor > 0)
        {
            return Err(bad());
        }
        debit_total = debit_total.checked_add(line.debit_minor).ok_or_else(bad)?;
        credit_total = credit_total
            .checked_add(line.credit_minor)
            .ok_or_else(bad)?;
        has_debit = has_debit || line.debit_minor > 0;
        has_credit = has_credit || line.credit_minor > 0;
    }
    if !has_debit || !has_credit || debit_total != credit_total {
        return Err("Debits and credits must balance.".into());
    }
    Ok(())
}

pub fn adjustment_prepare_body(input: &BookAdjustmentPrepareInput) -> Result<String, String> {
    validate_book_adjustment_prepare(input)?;
    let lines = input
        .lines
        .iter()
        .map(|line| {
            let mut row = serde_json::json!({
                "accountId": line.account_id,
                "debit": minor_text(line.debit_minor),
                "credit": minor_text(line.credit_minor),
            });
            if let Some(description) = &line.description {
                let text = description.trim();
                if !text.is_empty() {
                    row["description"] = Value::String(text.to_owned());
                }
            }
            row
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "chartId": input.chart_id,
        "periodId": input.period_id,
        "entryDate": input.entry_date,
        "lines": lines,
        "primaryJournalId": input.primary_journal_id,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn adjustment_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        "finance-book-adjustment-prepare",
        &[nonce],
    ))
}

pub fn validate_adjustment_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the book adjustment, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn adjustment_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_adjustment_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn adjustment_decision_key(post: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if post {
            "finance-book-adjustment-post"
        } else {
            "finance-book-adjustment-reject"
        },
        &[nonce],
    ))
}

pub fn validate_adjustment_reverse(
    expected_version: i64,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the book adjustment, then reverse it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a reversal reason of at least 3 characters (at most 2,000).".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose the reversal period.".into());
    }
    if !valid_date(entry_date) {
        return Err("Choose a valid reversal entry date.".into());
    }
    Ok(())
}

pub fn adjustment_reverse_body(
    expected_version: i64,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<String, String> {
    validate_adjustment_reverse(expected_version, reason, period_id, entry_date)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
        "periodId": period_id,
        "entryDate": entry_date,
    })
    .to_string())
}

pub fn adjustment_reverse_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        "finance-book-adjustment-reverse",
        &[nonce],
    ))
}

fn accrual_schedule_of(row: &Value) -> Option<AccrualSchedule> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "active" | "completed" | "cancelled"
    ) {
        return None;
    }
    let frequency = req_text(row, "frequency")?;
    if !matches!(frequency.as_str(), "monthly" | "quarterly" | "annual") {
        return None;
    }
    let currency = req_text(row, "currency")?;
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return None;
    }
    Some(AccrualSchedule {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        description: req_text(row, "description")?,
        debit_account_id: req_text(row, "debit_account_id").filter(|value| !value.is_empty())?,
        credit_account_id: req_text(row, "credit_account_id").filter(|value| !value.is_empty())?,
        debit_code: opt_str(row, "debit_code")?,
        debit_name: opt_str(row, "debit_name")?,
        credit_code: opt_str(row, "credit_code")?,
        credit_name: opt_str(row, "credit_name")?,
        currency,
        total_minor: req_minor(row, "total_minor").filter(|value| *value >= 1)?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        next_run_date: opt_str(row, "next_run_date")?,
        frequency,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
    })
}

fn accrual_run_of(row: &Value) -> Option<AccrualRun> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "prepared" | "posted" | "rejected") {
        return None;
    }
    Some(AccrualRun {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        schedule_id: req_text(row, "schedule_id").filter(|value| !value.is_empty())?,
        description: opt_str(row, "description")?,
        period_start: req_text(row, "period_start").filter(|value| valid_date(value))?,
        period_end: req_text(row, "period_end").filter(|value| valid_date(value))?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value >= 1)?,
        currency: req_text(row, "currency")?,
        journal_id: opt_str(row, "journal_id")?,
        schedule_version: req_minor(row, "schedule_version").filter(|value| *value >= 1)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
    })
}

fn accrual_account_of(row: &Value) -> Option<AccrualAccount> {
    Some(AccrualAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        currency: req_text(row, "currency")?,
    })
}

fn accrual_workspace_of(
    data: &Value,
    access: Access,
    current_user_id: Option<String>,
) -> Result<AccrualWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed accrual workspace".into());
    let rows = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| FinanceError::Unavailable(format!("missing accrual {key} list")))
    };
    let schedules = rows("schedules")?
        .iter()
        .map(|row| accrual_schedule_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AccrualSchedule>, FinanceError>>()?;
    let runs = rows("runs")?
        .iter()
        .map(|row| accrual_run_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AccrualRun>, FinanceError>>()?;
    let accounts = rows("accounts")?
        .iter()
        .map(|row| accrual_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AccrualAccount>, FinanceError>>()?;
    Ok(AccrualWorkspace {
        schedules,
        runs,
        accounts,
        access,
        current_user_id,
    })
}

fn created_accrual_of(
    data: &Value,
    input: &AccrualScheduleInput,
) -> Result<CreatedAccrual, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created accrual".into());
    let created = CreatedAccrual {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        description: req_text(data, "description").ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        period_count: req_minor(data, "periodCount")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        total: req_text(data, "total").ok_or_else(malformed)?,
    };
    if created.status != "draft"
        || created.version != 1
        || created.description != input.description.trim()
    {
        return Err(malformed());
    }
    let wanted = parse_minor(&input.total).ok_or_else(malformed)?;
    if parse_minor(&created.total) != Some(wanted) {
        return Err(malformed());
    }
    Ok(created)
}

fn decided_accrual_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    approve: bool,
) -> Result<DecidedAccrual, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed accrual decision".into());
    let decided = DecidedAccrual {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id
        || decided.status != if approve { "active" } else { "cancelled" }
        || decided.version != wanted
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn prepared_run_of(data: &Value, schedule_id: &str) -> Result<PreparedAccrualRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared accrual run".into());
    let prepared = PreparedAccrualRun {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        schedule_id: req_text(data, "scheduleId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        journal_id: req_text(data, "journalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        period_start: req_text(data, "periodStart")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        period_end: req_text(data, "periodEnd")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        amount_minor: req_minor(data, "amountMinor")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if prepared.schedule_id != schedule_id || prepared.status != "prepared" || prepared.version != 1
    {
        return Err(malformed());
    }
    Ok(prepared)
}

fn posted_run_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<PostedAccrualRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed posted accrual run".into());
    let posted = PostedAccrualRun {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: req_text(data, "journalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if posted.id != id || posted.status != "posted" || posted.version != wanted {
        return Err(malformed());
    }
    Ok(posted)
}

pub fn validate_accrual_create(input: &AccrualScheduleInput) -> Result<(), String> {
    let bad = || "Review the accrual schedule details.".to_owned();
    let description = input.description.trim();
    if !(3..=240).contains(&description.encode_utf16().count()) {
        return Err(bad());
    }
    if input.debit_account_id.is_empty() || input.credit_account_id.is_empty() {
        return Err(bad());
    }
    if input.debit_account_id == input.credit_account_id {
        return Err("Debit and credit accounts must be different.".into());
    }
    let currency = input.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(bad());
    }
    let total = parse_minor(&input.total).ok_or_else(bad)?;
    if total < 1 {
        return Err(bad());
    }
    if input
        .total
        .trim()
        .split_once('.')
        .is_some_and(|(_, fraction)| {
            fraction.is_empty()
                || fraction.len() > 2
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(bad());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err(bad());
    }
    if input.end_date.trim() < input.start_date.trim() {
        return Err("Accrual end date must follow the start date.".into());
    }
    if !matches!(input.frequency.as_str(), "monthly" | "quarterly" | "annual") {
        return Err(bad());
    }
    Ok(())
}

pub fn accrual_create_body(input: &AccrualScheduleInput) -> Result<String, String> {
    validate_accrual_create(input)?;
    Ok(serde_json::json!({
        "description": input.description.trim(),
        "debitAccountId": input.debit_account_id,
        "creditAccountId": input.credit_account_id,
        "currency": input.currency.trim().to_uppercase(),
        "total": input.total.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
        "frequency": input.frequency,
    })
    .to_string())
}

pub fn accrual_create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-accrual-create", &[nonce]))
}

pub fn validate_accrual_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the accrual, then decide it again.".into());
    }
    if !(3..=1000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 1,000).".into());
    }
    Ok(())
}

pub fn accrual_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_accrual_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn accrual_decision_key(approve: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if approve {
            "finance-accrual-approve"
        } else {
            "finance-accrual-cancel"
        },
        &[nonce],
    ))
}

pub fn accrual_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-accrual-prepare", &[nonce]))
}

pub fn accrual_post_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-accrual-post", &[nonce]))
}

pub fn year_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "post" => Some("post"),
        "reject" => Some("reject"),
        "cancel" => Some("cancel"),
        _ => None,
    }
}

fn year_closing_of(row: &Value) -> Option<YearClosing> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "cancelled"
    ) {
        return None;
    }
    Some(YearClosing {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        period_id: req_text(row, "period_id").filter(|value| !value.is_empty())?,
        retained_earnings_account_id: req_text(row, "retained_earnings_account_id")
            .filter(|value| !value.is_empty())?,
        profit_minor: req_minor(row, "profit_minor")?,
        status,
        journal_id: opt_text(row, "journal_id")?,
        reason: req_text(row, "reason")?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn year_closing_account_of(row: &Value) -> Option<YearClosingAccount> {
    Some(YearClosingAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        category: req_text(row, "category")?,
        status: req_text(row, "status")?,
    })
}

fn year_closing_workspace_of(
    data: &Value,
    chart_id: &str,
    access: Access,
    current_user_id: Option<String>,
) -> Result<YearClosingWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed year closing workspace".into());
    let rows = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| FinanceError::Unavailable(format!("missing year closing {key} list")))
    };
    let closings = rows("closings")?
        .iter()
        .map(|row| year_closing_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<YearClosing>, FinanceError>>()?;
    if closings.iter().any(|item| item.chart_id != chart_id) {
        return Err(malformed());
    }
    let accounts = rows("accounts")?
        .iter()
        .map(|row| year_closing_account_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<YearClosingAccount>, FinanceError>>()?;
    Ok(YearClosingWorkspace {
        closings,
        accounts,
        access,
        current_user_id,
    })
}

fn prepared_year_closing_of(data: &Value) -> Result<PreparedYearClosing, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared year closing".into());
    let prepared = PreparedYearClosing {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        profit_minor: req_minor(data, "profitMinor").ok_or_else(malformed)?,
        source_fingerprint: req_text(data, "sourceFingerprint")
            .filter(|value| value.len() == 64)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_year_closing_of(
    data: &Value,
    id: &str,
    action: &'static str,
    expected_version: i64,
) -> Result<DecidedYearClosing, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed year closing decision".into());
    let decided = DecidedYearClosing {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        profit_minor: req_minor(data, "profitMinor").ok_or_else(malformed)?,
        journal_id: opt_text(data, "journalId").ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let (status, posted) = match action {
        "post" => ("posted", true),
        "reject" => ("rejected", false),
        _ => ("cancelled", false),
    };
    if decided.id != id
        || decided.status != status
        || decided.version != wanted
        || decided
            .journal_id
            .as_deref()
            .is_some_and(|value| value.is_empty())
        || posted != decided.journal_id.is_some()
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn year_reason(reason: &str) -> Result<String, String> {
    let trimmed = reason.trim();
    if !(10..=4000).contains(&trimmed.encode_utf16().count()) {
        return Err("Give a reason of at least 10 characters (at most 4,000).".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_year_closing_prepare(input: &YearClosingPrepareInput) -> Result<(), String> {
    let bad = || "Review the fiscal closing details.".to_owned();
    if input.chart_id.trim().is_empty()
        || input.period_id.trim().is_empty()
        || input.retained_earnings_account_id.trim().is_empty()
    {
        return Err(bad());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err(bad());
    }
    if input.end_date.trim() <= input.start_date.trim() {
        return Err("The fiscal closing end date must follow its start date.".into());
    }
    year_reason(&input.reason).map(|_| ()).map_err(|_| bad())
}

pub fn year_closing_prepare_body(input: &YearClosingPrepareInput) -> Result<String, String> {
    validate_year_closing_prepare(input)?;
    Ok(serde_json::json!({
        "chartId": input.chart_id.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
        "periodId": input.period_id.trim(),
        "retainedEarningsAccountId": input.retained_earnings_account_id.trim(),
        "reason": year_reason(&input.reason)?,
    })
    .to_string())
}

pub fn year_closing_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-year-closing-prepare", &[nonce]))
}

pub fn validate_year_closing_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the fiscal closing, then decide it again.".into());
    }
    year_reason(reason).map(|_| ())
}

pub fn year_closing_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_year_closing_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": year_reason(reason)?,
    })
    .to_string())
}

pub fn year_closing_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match year_action(action)? {
        "post" => "finance-year-closing-post",
        "reject" => "finance-year-closing-reject",
        _ => "finance-year-closing-cancel",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub const PROFILE_STANDARD: &str = "TFRS for NPAEs";
pub const PROFILE_TAX_BASIS: &str = "current_tax";
pub const PROFILE_INVENTORY_POLICY: &str = "moving_average";
pub const PROFILE_DEPRECIATION_POLICY: &str = "straight_line";

pub fn profile_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn profile_evidence(value: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if !(10..=4000).contains(&trimmed.encode_utf16().count()) {
        return Err("Give evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_profile_prepare(input: &AccountingProfilePrepareInput) -> Result<(), String> {
    let bad = || "Review the statutory accounting profile details.".to_owned();
    let chart = input.statutory_chart_id.trim();
    if chart.is_empty() || chart.encode_utf16().count() > 128 {
        return Err(bad());
    }
    if !(1..=12).contains(&input.fiscal_start_month) {
        return Err("Choose a fiscal start month from 1 to 12.".into());
    }
    if !valid_date(input.effective_date.trim()) {
        return Err(bad());
    }
    profile_evidence(&input.eligibility_evidence).map_err(|_| bad())?;
    profile_evidence(&input.policy_evidence).map_err(|_| bad())?;
    Ok(())
}

pub fn profile_prepare_body(input: &AccountingProfilePrepareInput) -> Result<String, String> {
    validate_profile_prepare(input)?;
    Ok(serde_json::json!({
        "statutoryChartId": input.statutory_chart_id.trim(),
        "standard": PROFILE_STANDARD,
        "fiscalStartMonth": input.fiscal_start_month,
        "effectiveDate": input.effective_date.trim(),
        "eligibilityEvidence": profile_evidence(&input.eligibility_evidence)?,
        "policyEvidence": profile_evidence(&input.policy_evidence)?,
        "taxBasis": PROFILE_TAX_BASIS,
        "inventoryPolicy": PROFILE_INVENTORY_POLICY,
        "depreciationPolicy": PROFILE_DEPRECIATION_POLICY,
    })
    .to_string())
}

pub fn profile_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-accounting-profile-prepare", &[nonce]))
}

pub fn validate_profile_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the accounting profile, then decide it again.".into());
    }
    profile_evidence(reason).map(|_| ())
}

pub fn profile_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_profile_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": profile_evidence(reason)?,
    })
    .to_string())
}

pub fn profile_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match profile_action(action)? {
        "approve" => "finance-accounting-profile-approve",
        _ => "finance-accounting-profile-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

fn accounting_profile_of(row: &Value) -> Option<AccountingProfile> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "approved" | "rejected") {
        return None;
    }
    let fiscal_start_month = req_minor(row, "fiscal_start_month")?;
    if !(1..=12).contains(&fiscal_start_month) {
        return None;
    }
    let effective_date = req_text(row, "effective_date")?;
    if !valid_date(&effective_date) {
        return None;
    }
    Some(AccountingProfile {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        statutory_chart_id: req_text(row, "statutory_chart_id")
            .filter(|value| !value.is_empty())?,
        chart_name: req_text(row, "chart_name").filter(|value| !value.is_empty())?,
        base_currency: req_text(row, "base_currency").filter(|value| !value.is_empty())?,
        standard: req_text(row, "standard").filter(|value| !value.is_empty())?,
        fiscal_start_month,
        effective_date,
        eligibility_evidence: req_text(row, "eligibility_evidence")
            .filter(|value| !value.is_empty())?,
        policy_evidence: req_text(row, "policy_evidence").filter(|value| !value.is_empty())?,
        tax_basis: req_text(row, "tax_basis").filter(|value| !value.is_empty())?,
        inventory_policy: req_text(row, "inventory_policy").filter(|value| !value.is_empty())?,
        depreciation_policy: req_text(row, "depreciation_policy")
            .filter(|value| !value.is_empty())?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        review_reason: opt_text(row, "review_reason")?,
    })
}

fn prepared_profile_of(data: &Value) -> Result<PreparedAccountingProfile, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared accounting profile".into());
    let prepared = PreparedAccountingProfile {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_profile_of(
    data: &Value,
    id: &str,
    action: &'static str,
    expected_version: i64,
) -> Result<DecidedAccountingProfile, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed accounting profile decision".into());
    let decided = DecidedAccountingProfile {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let status = match action {
        "approve" => "approved",
        _ => "rejected",
    };
    if decided.id != id || decided.status != status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn period_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "begin" => Some("begin"),
        "cancel" => Some("cancel"),
        "close" => Some("close"),
        "reopen" => Some("reopen"),
        _ => None,
    }
}

fn period_close_period_of(row: &Value) -> Option<PeriodClosePeriod> {
    let state = req_text(row, "state")?;
    if !matches!(state.as_str(), "open" | "closing" | "closed") {
        return None;
    }
    Some(PeriodClosePeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        state,
        close_version: req_minor(row, "close_version").filter(|value| *value >= 0)?,
        close_started_by: opt_text(row, "close_started_by")?,
        closed_by: opt_text(row, "closed_by")?,
        reconciliation_hash: opt_text(row, "reconciliation_hash")?,
    })
}

fn period_readiness_of(data: &Value) -> Option<PeriodCloseReadiness> {
    let count = |key: &str| req_minor(data, key).filter(|value| *value >= 0);
    Some(PeriodCloseReadiness {
        draft_journals: count("draftJournals")?,
        draft_invoices: count("draftInvoices")?,
        unmatched_bank: count("unmatchedBank")?,
        open_manufacturing: count("openManufacturing")?,
        pending_calculations: count("pendingCalculations")?,
    })
}

fn close_reconciliation_of(row: &Value) -> Option<CloseReconciliation> {
    Some(CloseReconciliation {
        kind: req_text(row, "kind").filter(|value| !value.is_empty())?,
        account_id: req_text(row, "accountId").filter(|value| !value.is_empty())?,
        account_code: req_text(row, "accountCode")?,
        account_name: req_text(row, "accountName")?,
        chart_name: req_text(row, "chartName")?,
        currency: req_text(row, "currency")?,
        ledger_minor: req_minor(row, "ledgerMinor")?,
        source_minor: req_minor(row, "sourceMinor")?,
        difference_minor: req_minor(row, "differenceMinor")?,
    })
}

fn close_reconciliations_of(
    data: &Value,
) -> Result<Vec<CloseReconciliation>, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed close reconciliation".into());
    data.get("reconciliations")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
        .iter()
        .map(|row| close_reconciliation_of(row).ok_or_else(malformed))
        .collect()
}

fn period_close_workspace_of(
    data: &Value,
    id: &str,
    access: Access,
    current_user_id: Option<String>,
) -> Result<PeriodCloseWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed period close workspace".into());
    let period = data
        .get("period")
        .ok_or_else(malformed)
        .and_then(|row| period_close_period_of(row).ok_or_else(malformed))?;
    if period.id != id {
        return Err(malformed());
    }
    let readiness = data
        .get("readiness")
        .and_then(period_readiness_of)
        .ok_or_else(malformed)?;
    let count = |key: &str| {
        req_minor(data, key)
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)
    };
    let pending_tax = count("pendingTax")?;
    let pending_source_tasks = count("pendingSourceTasks")?;
    let vat_ready = match data.get("vat") {
        Some(Value::Null) | None => None,
        Some(row) => Some(
            row.get("ready")
                .and_then(Value::as_bool)
                .ok_or_else(malformed)?,
        ),
    };
    let reconciliation_ready = data
        .get("reconciliationReady")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let blockers = count("blockers")?;
    let wanted = readiness.total() + pending_tax + pending_source_tasks + i64::from(!reconciliation_ready);
    if blockers != wanted {
        return Err(malformed());
    }
    Ok(PeriodCloseWorkspace {
        period,
        readiness,
        pending_tax,
        pending_source_tasks,
        supplier_bills: count("supplierBills")?,
        supplier_bank: count("supplierBank")?,
        refunds: count("refunds")?,
        reconciliations: close_reconciliations_of(data)?,
        vat_ready,
        reconciliation_ready,
        blockers,
        access,
        current_user_id,
    })
}

fn period_close_result_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: Option<i64>,
) -> Result<PeriodCloseResult, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed period close result".into());
    let result = PeriodCloseResult {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        state: req_text(data, "state").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        reconciliation_hash: req_text(data, "reconciliationHash").ok_or_else(malformed)?,
        readiness: data
            .get("readiness")
            .and_then(period_readiness_of)
            .ok_or_else(malformed)?,
        reconciliations: close_reconciliations_of(data)?,
    };
    let wanted_state = match period_action(action) {
        Some("begin") => "closing",
        Some("close") => "closed",
        Some("cancel" | "reopen") => "open",
        _ => return Err(malformed()),
    };
    let version_ok = match expected_version {
        Some(expected) => expected
            .checked_add(1)
            .is_some_and(|wanted| wanted == result.version),
        None => true,
    };
    if result.id != id || result.state != wanted_state || !version_ok {
        return Err(malformed());
    }
    Ok(result)
}

fn created_period_of(
    data: &Value,
    input: &PeriodCreateInput,
) -> Result<CreatedPeriod, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created period".into());
    let created = CreatedPeriod {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        name: req_text(data, "name").ok_or_else(malformed)?,
        start_date: req_text(data, "startDate").ok_or_else(malformed)?,
        end_date: req_text(data, "endDate").ok_or_else(malformed)?,
        state: req_text(data, "state").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
    };
    if created.name != input.name.trim()
        || created.start_date != input.start_date.trim()
        || created.end_date != input.end_date.trim()
        || created.state != "open"
    {
        return Err(malformed());
    }
    Ok(created)
}

pub fn validate_period_create(input: &PeriodCreateInput) -> Result<(), String> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("Use a period name of at most 100 characters.".into());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err("Use valid start and end dates (YYYY-MM-DD).".into());
    }
    if input.end_date.trim() < input.start_date.trim() {
        return Err("The period end date must not precede its start date.".into());
    }
    Ok(())
}

pub fn period_create_body(input: &PeriodCreateInput) -> Result<String, String> {
    validate_period_create(input)?;
    Ok(serde_json::json!({
        "name": input.name.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
    })
    .to_string())
}

pub fn period_create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-period-create", &[nonce]))
}

pub fn validate_period_cancel(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the period close, then cancel it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        return Err("Give a cancellation reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn period_cancel_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_period_cancel(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_period_proof(expected_version: i64, proof: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the period close, then decide it again.".into());
    }
    let trimmed = proof.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 2000 {
        return Err("Record review evidence of at most 2,000 characters.".into());
    }
    Ok(())
}

pub fn period_proof_body(expected_version: i64, proof: &str) -> Result<String, String> {
    validate_period_proof(expected_version, proof)?;
    Ok(serde_json::json!({
        "proof": proof.trim(),
        "expectedVersion": expected_version,
    })
    .to_string())
}

pub fn period_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match period_action(action)? {
        "begin" => "finance-period-begin",
        "cancel" => "finance-period-cancel",
        "close" => "finance-period-close",
        _ => "finance-period-reopen",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn calc_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "review" => Some("review"),
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn calc_kind_ok(kind: &str) -> bool {
    matches!(
        kind,
        "allocation"
            | "cash_flow"
            | "consolidation"
            | "thai_statutory"
            | "manufacturing_cost"
            | "reconciliation"
    )
}

fn calc_run_of(row: &Value) -> Option<CalcRun> {
    let kind = req_text(row, "kind")?;
    if !calc_kind_ok(&kind) {
        return None;
    }
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared" | "reviewed" | "approved" | "stale" | "posted" | "published" | "rejected"
    ) {
        return None;
    }
    Some(CalcRun {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        kind,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        currency_scale: req_minor(row, "currency_scale").filter(|value| (0..=12).contains(value))?,
        policy_id: opt_text(row, "policy_id")?,
        policy_version: req_minor(row, "policy_version").filter(|value| *value >= 1)?,
        period_id: opt_text(row, "period_id")?,
        source_hash: req_text(row, "source_hash")?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        approved_by: opt_text(row, "approved_by")?,
        journal_id: opt_text(row, "journal_id")?,
    })
}

fn calc_count_of(row: &Value) -> Option<CalcCount> {
    let kind = req_text(row, "kind")?;
    if !calc_kind_ok(&kind) {
        return None;
    }
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared" | "reviewed" | "approved" | "stale" | "posted" | "published" | "rejected"
    ) {
        return None;
    }
    Some(CalcCount {
        kind,
        status,
        count: req_minor(row, "count").filter(|value| *value >= 1)?,
    })
}

fn calc_labels_of(data: &Value) -> Option<Vec<CalcLabel>> {
    let object = data.get("labels")?.as_object()?;
    let mut labels = Vec::with_capacity(object.len());
    for (kind, value) in object {
        if !calc_kind_ok(kind) {
            return None;
        }
        let label = value.as_str().filter(|item| !item.is_empty())?;
        labels.push(CalcLabel {
            kind: kind.clone(),
            label: label.to_owned(),
        });
    }
    labels.sort_by(|left, right| left.kind.cmp(&right.kind));
    if labels.len() != 6 {
        return None;
    }
    Some(labels)
}

fn engine_workspace_of(
    data: &Value,
    access: Access,
    current_user_id: Option<String>,
) -> Result<EngineWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed engine workspace".into());
    let runs = rows_of(data, "runs", "calculation run")?
        .iter()
        .map(|row| calc_run_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<CalcRun>, FinanceError>>()?;
    let counts = rows_of(data, "counts", "calculation count")?
        .iter()
        .map(|row| calc_count_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<CalcCount>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "period")?
        .iter()
        .map(|row| period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
    let labels = calc_labels_of(data).ok_or_else(malformed)?;
    Ok(EngineWorkspace {
        runs,
        counts,
        periods,
        labels,
        access,
        current_user_id,
    })
}

fn calc_event_of(row: &Value) -> Option<CalcEvent> {
    Some(CalcEvent {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        run_id: req_text(row, "run_id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        action: req_text(row, "action").filter(|value| !value.is_empty())?,
        actor_id: req_text(row, "actor_id").filter(|value| !value.is_empty())?,
        reason: req_text(row, "reason")?,
        result_hash: req_text(row, "result_hash")?,
        created_at: req_minor(row, "created_at")?,
    })
}

fn calc_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    current_user_id: Option<String>,
) -> Result<CalcDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed calculation run detail".into());
    let run = calc_run_of(data).ok_or_else(malformed)?;
    if run.id != id {
        return Err(malformed());
    }
    let text_of = |key: &str| {
        data.get(key)
            .filter(|value| !matches!(value, Value::Null))
            .map(Value::to_string)
            .ok_or_else(malformed)
    };
    let input = text_of("input")?;
    let result = text_of("result")?;
    let explanation_value = data.get("explanation").cloned().ok_or_else(malformed)?;
    if matches!(explanation_value, Value::Null) {
        return Err(malformed());
    }
    let engine = explanation_value
        .get("engine")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let events = rows_of(data, "events", "calculation event")?
        .iter()
        .map(|row| {
            let event = calc_event_of(row).ok_or_else(malformed)?;
            if event.run_id != id {
                return Err(malformed());
            }
            Ok(event)
        })
        .collect::<Result<Vec<CalcEvent>, FinanceError>>()?;
    Ok(CalcDetail {
        run,
        input,
        result,
        explanation: explanation_value.to_string(),
        engine,
        events,
        access,
        current_user_id,
    })
}

fn decided_calc_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedCalc, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed calculation decision".into());
    let decided = DecidedCalc {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    let wanted_status = match calc_action(action) {
        Some("review") => "reviewed",
        Some("approve") => "approved",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id || decided.status != wanted_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

pub fn validate_calc_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the calculation run, then decide it again.".into());
    }
    if !(3..=1000).contains(&reason.trim().chars().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 1,000).".into());
    }
    Ok(())
}

pub fn calc_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_calc_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn calc_decision_key(action: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let scope = match calc_action(action)? {
        "review" => "finance-calculation-review",
        "approve" => "finance-calculation-approve",
        _ => "finance-calculation-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn asset_policy_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

pub fn asset_run_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "post" => Some("post"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn asset_terms_of(value: &Value) -> Option<AssetBookTerms> {
    let chart_id = req_text(value, "chartId").filter(|item| !item.is_empty())?;
    let policy = value.get("policy")?;
    let method = req_text(policy, "method")?;
    let annual_rate_bps = match policy.get("annualRateBps") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        Some(_) => return None,
    };
    let total_units = match policy.get("totalUnits") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        Some(_) => return None,
    };
    let terms_ok = match method.as_str() {
        "straight_line" => annual_rate_bps.is_none() && total_units.is_none(),
        "declining_balance" => {
            matches!(annual_rate_bps, Some(1..=10_000)) && total_units.is_none()
        }
        "units_of_production" => {
            matches!(total_units, Some(1..=1_000_000_000)) && annual_rate_bps.is_none()
        }
        _ => false,
    };
    if !terms_ok {
        return None;
    }
    Some(AssetBookTerms {
        chart_id,
        method,
        annual_rate_bps,
        total_units,
    })
}

fn asset_content_of(text: &str) -> Option<AssetPolicyContent> {
    let data: Value = serde_json::from_str(text).ok()?;
    let asset_id = req_text(&data, "assetId").filter(|item| !item.is_empty())?;
    let book_rows = data.get("books")?.as_array()?;
    if !(1..=20).contains(&book_rows.len()) {
        return None;
    }
    let mut books = Vec::with_capacity(book_rows.len());
    for row in book_rows {
        books.push(asset_terms_of(row)?);
    }
    let mut seen: Vec<&str> = Vec::with_capacity(books.len());
    for book in &books {
        if seen.contains(&book.chart_id.as_str()) {
            return None;
        }
        seen.push(book.chart_id.as_str());
    }
    let object = data.get("dimensions")?.as_object()?;
    let mut dimensions: Vec<(String, String)> = Vec::with_capacity(object.len());
    for (key, value) in object {
        dimensions.push((key.clone(), value.as_str()?.to_owned()));
    }
    dimensions.sort();
    Some(AssetPolicyContent {
        asset_id,
        books,
        dimensions,
    })
}

fn asset_basis_of(text: &str) -> Option<AssetPolicyBasis> {
    let data: Value = serde_json::from_str(text).ok()?;
    let ordinal = req_minor(&data, "ordinal").filter(|value| *value >= 0)?;
    let through_date = req_text(&data, "throughDate").filter(|value| valid_date(value))?;
    let rows = data.get("books")?.as_array()?;
    let mut books = Vec::with_capacity(rows.len());
    for row in rows {
        books.push(AssetPolicyBasisBook {
            chart_id: req_text(row, "chartId").filter(|item| !item.is_empty())?,
            accumulated: req_text(row, "accumulated").filter(|item| !item.is_empty())?,
            units: req_minor(row, "units").filter(|value| *value >= 0)?,
        });
    }
    Some(AssetPolicyBasis {
        ordinal,
        through_date,
        books,
    })
}

fn asset_policy_of(row: &Value) -> Option<AssetPolicy> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "active" | "superseded" | "rejected") {
        return None;
    }
    let asset_id = req_text(row, "asset_id").filter(|item| !item.is_empty())?;
    let content = asset_content_of(&req_text(row, "content_json")?)?;
    if content.asset_id != asset_id {
        return None;
    }
    let basis = match row.get("basis_json") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(Value::String(text)) => Some(asset_basis_of(text)?),
        Some(_) => return None,
    };
    Some(AssetPolicy {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_id,
        parent_id: opt_text(row, "parent_id")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        content,
        source_hash: req_text(row, "source_hash").filter(|item| !item.is_empty())?,
        prepared_by: req_text(row, "prepared_by").filter(|item| !item.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        reason: req_text(row, "reason")?,
        basis,
    })
}

fn asset_ref_of(row: &Value) -> Option<AssetRef> {
    let status = req_text(row, "status")?;
    if status != "in_service" {
        return None;
    }
    Some(AssetRef {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_number: req_text(row, "asset_number")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chart_id").filter(|item| !item.is_empty())?,
        currency: req_text(row, "currency").filter(|item| !item.is_empty())?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        in_service_date: req_text(row, "in_service_date").filter(|value| valid_date(value))?,
        accumulated_depreciation_minor: req_minor(row, "accumulated_depreciation_minor")
            .filter(|value| *value >= 0)?,
        completed_depreciation_months: req_minor(row, "completed_depreciation_months")
            .filter(|value| *value >= 0)?,
    })
}

fn asset_book_of(row: &Value) -> Option<AssetBook> {
    Some(AssetBook {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        name: req_text(row, "name")?,
        primary_chart_id: opt_text(row, "primary_chart_id")?,
    })
}

fn asset_period_of(row: &Value) -> Option<PeriodRef> {
    Some(PeriodRef {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date")?,
        end_date: req_text(row, "end_date")?,
        state: "open".to_owned(),
    })
}

fn asset_run_book_of(row: &Value) -> Option<AssetPolicyRunBook> {
    Some(AssetPolicyRunBook {
        chart_id: req_text(row, "chartId").filter(|item| !item.is_empty())?,
        amount: req_text(row, "amount").filter(|item| !item.is_empty())?,
        accumulated: req_text(row, "accumulated").filter(|item| !item.is_empty())?,
        units: req_minor(row, "units").filter(|value| *value >= 0)?,
    })
}

fn asset_run_result_of(value: &Value) -> Option<AssetPolicyRunResult> {
    let rows = value.get("books")?.as_array()?;
    let mut books = Vec::with_capacity(rows.len());
    for row in rows {
        books.push(asset_run_book_of(row)?);
    }
    Some(AssetPolicyRunResult {
        ordinal: req_minor(value, "ordinal").filter(|item| *item >= 1)?,
        units: req_minor(value, "units").filter(|item| *item >= 0)?,
        books,
    })
}

fn asset_ref_list(text: &str) -> Option<Vec<String>> {
    let data: Value = serde_json::from_str(text).ok()?;
    let rows = data.as_array()?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id = match row {
            Value::String(value) if !value.is_empty() => value.clone(),
            Value::Object(_) => req_text(row, "id").filter(|item| !item.is_empty())?,
            _ => return None,
        };
        out.push(id);
    }
    Some(out)
}

fn asset_run_of(row: &Value) -> Option<AssetPolicyRun> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "posted" | "rejected" | "reversed") {
        return None;
    }
    let result_text = req_text(row, "result_json")?;
    let result_value: Value = serde_json::from_str(&result_text).ok()?;
    Some(AssetPolicyRun {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_id: req_text(row, "asset_id").filter(|item| !item.is_empty())?,
        policy_id: req_text(row, "policy_id").filter(|item| !item.is_empty())?,
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        result: asset_run_result_of(&result_value)?,
        journal_ids: asset_ref_list(&req_text(row, "journal_ids_json")?)?,
        reversal_ids: asset_ref_list(&req_text(row, "reversal_ids_json")?)?,
        prepared_by: req_text(row, "prepared_by").filter(|item| !item.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        reason: req_text(row, "reason")?,
    })
}

fn asset_policy_workspace_of(
    data: &Value,
    access: Access,
    current_user_id: Option<String>,
) -> Result<AssetPolicyWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset policy workspace".into());
    let policies = rows_of(data, "policies", "asset policy")?
        .iter()
        .map(|row| asset_policy_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetPolicy>, FinanceError>>()?;
    let runs = rows_of(data, "runs", "asset policy run")?
        .iter()
        .map(|row| asset_run_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetPolicyRun>, FinanceError>>()?;
    let assets = rows_of(data, "assets", "asset")?
        .iter()
        .map(|row| asset_ref_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetRef>, FinanceError>>()?;
    let books = rows_of(data, "books", "asset book")?
        .iter()
        .map(|row| asset_book_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetBook>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "period")?
        .iter()
        .map(|row| asset_period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
    Ok(AssetPolicyWorkspace {
        policies,
        runs,
        assets,
        books,
        periods,
        access,
        current_user_id,
    })
}

fn asset_result_head(data: &Value) -> Option<(String, String, i64)> {
    Some((
        req_text(data, "id").filter(|item| !item.is_empty())?,
        req_text(data, "status")?,
        req_minor(data, "version")?,
    ))
}

fn prepared_asset_policy_of(data: &Value) -> Result<PreparedAssetPolicy, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared asset policy".into());
    let (id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    if status != "draft" || version != 1 {
        return Err(malformed());
    }
    Ok(PreparedAssetPolicy {
        id,
        status,
        version,
    })
}

fn decided_asset_policy_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedAssetPolicy, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset policy decision".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted_status = match asset_policy_action(action) {
        Some("approve") => "active",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if found_id != id || status != wanted_status || version != wanted {
        return Err(malformed());
    }
    Ok(DecidedAssetPolicy {
        id: found_id,
        status,
        version,
    })
}

fn asset_string_list(data: &Value, key: &str) -> Option<Vec<String>> {
    let rows = data.get(key)?.as_array()?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(row.as_str().filter(|item| !item.is_empty())?.to_owned());
    }
    Some(out)
}

fn prepared_asset_run_of(data: &Value) -> Result<PreparedAssetPolicyRun, FinanceError> {
    let malformed = || {
        FinanceError::Unavailable("malformed prepared asset depreciation run".into())
    };
    let (id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    if status != "draft" || version != 1 {
        return Err(malformed());
    }
    let result_value = data.get("result").ok_or_else(malformed)?;
    let result = asset_run_result_of(result_value).ok_or_else(malformed)?;
    Ok(PreparedAssetPolicyRun {
        id,
        status,
        version,
        result,
    })
}

fn decided_asset_run_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedAssetPolicyRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset depreciation decision".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted_status = match asset_run_action(action) {
        Some("post") => "posted",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let journal_ids = asset_string_list(data, "journalIds").ok_or_else(malformed)?;
    if found_id != id || status != wanted_status || version != wanted {
        return Err(malformed());
    }
    Ok(DecidedAssetPolicyRun {
        id: found_id,
        status,
        version,
        journal_ids,
    })
}

fn reversed_asset_run_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedAssetPolicyRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset depreciation reversal".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let reversal_journal_ids =
        asset_string_list(data, "reversalJournalIds").ok_or_else(malformed)?;
    if found_id != id || status != "reversed" || version != wanted {
        return Err(malformed());
    }
    Ok(ReversedAssetPolicyRun {
        id: found_id,
        status,
        version,
        reversal_journal_ids,
    })
}

fn asset_reason_ok(reason: &str) -> bool {
    (3..=2000).contains(&reason.trim().encode_utf16().count())
}

fn asset_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_990).contains(&version)
}

fn asset_book_input_ok(book: &AssetPolicyBookInput) -> bool {
    if book.chart_id.encode_utf16().count() < 1 {
        return false;
    }
    match book.method.as_str() {
        "straight_line" => book.annual_rate_bps.is_none() && book.total_units.is_none(),
        "declining_balance" => {
            matches!(book.annual_rate_bps, Some(1..=10_000)) && book.total_units.is_none()
        }
        "units_of_production" => {
            matches!(book.total_units, Some(1..=1_000_000_000)) && book.annual_rate_bps.is_none()
        }
        _ => false,
    }
}

pub fn validate_asset_prepare(input: &AssetPolicyPrepareInput) -> Result<(), String> {
    let bad = || "Review the depreciation policy details.".to_owned();
    if input.asset_id.encode_utf16().count() < 1
        || !asset_version_ok(input.expected_version)
        || input
            .parent_version
            .is_some_and(|version| !asset_version_ok(version))
        || input
            .parent_id
            .as_ref()
            .is_some_and(|id| id.encode_utf16().count() < 1)
        || input
            .effective_date
            .as_ref()
            .is_some_and(|date| !valid_date(date))
        || !(1..=20).contains(&input.books.len())
        || !asset_reason_ok(&input.reason)
    {
        return Err(bad());
    }
    let mut charts: Vec<&str> = Vec::with_capacity(input.books.len());
    for book in &input.books {
        if !asset_book_input_ok(book) || charts.contains(&book.chart_id.as_str()) {
            return Err(bad());
        }
        charts.push(book.chart_id.as_str());
    }
    let mut keys: Vec<&str> = Vec::with_capacity(input.dimensions.len());
    for (key, value) in &input.dimensions {
        if key.trim().is_empty()
            || key.encode_utf16().count() > 160
            || value.encode_utf16().count() > 2000
            || keys.contains(&key.as_str())
        {
            return Err(bad());
        }
        keys.push(key.as_str());
    }
    Ok(())
}

fn asset_book_body(book: &AssetPolicyBookInput) -> Value {
    let policy = match book.method.as_str() {
        "declining_balance" => serde_json::json!({
            "method": "declining_balance",
            "annualRateBps": book.annual_rate_bps.unwrap_or_default(),
        }),
        "units_of_production" => serde_json::json!({
            "method": "units_of_production",
            "totalUnits": book.total_units.unwrap_or_default(),
        }),
        _ => serde_json::json!({ "method": "straight_line" }),
    };
    serde_json::json!({
        "chartId": book.chart_id,
        "policy": policy,
    })
}

pub fn asset_prepare_body(input: &AssetPolicyPrepareInput) -> Result<String, String> {
    validate_asset_prepare(input)?;
    let mut body = serde_json::json!({
        "assetId": input.asset_id,
        "expectedVersion": input.expected_version,
        "books": input.books.iter().map(asset_book_body).collect::<Vec<_>>(),
        "dimensions": input
            .dimensions
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect::<serde_json::Map<String, Value>>(),
        "reason": input.reason.trim(),
    });
    let Some(object) = body.as_object_mut() else {
        return Err("Review the depreciation details.".to_owned());
    };
    if let Some(parent_id) = &input.parent_id {
        object.insert("parentId".to_owned(), Value::String(parent_id.clone()));
    }
    if let Some(parent_version) = input.parent_version {
        object.insert(
            "parentVersion".to_owned(),
            serde_json::json!(parent_version),
        );
    }
    if let Some(effective_date) = &input.effective_date {
        object.insert(
            "effectiveDate".to_owned(),
            Value::String(effective_date.clone()),
        );
    }
    if let Some(adopt_legacy) = input.adopt_legacy {
        object.insert("adoptLegacy".to_owned(), serde_json::json!(adopt_legacy));
    }
    Ok(body.to_string())
}

pub fn validate_asset_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !asset_version_ok(expected_version) {
        return Err("Refresh the depreciation record, then decide it again.".into());
    }
    if !asset_reason_ok(reason) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn asset_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_asset_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

fn valid_month(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && text[..4].bytes().all(|byte| byte.is_ascii_digit())
        && matches!(text.get(5..7), Some("01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"))
}

pub fn validate_asset_run_prepare(input: &AssetPolicyRunInput) -> Result<(), String> {
    let bad = || "Review the depreciation run details.".to_owned();
    if !asset_version_ok(input.expected_version)
        || input.period_id.encode_utf16().count() < 1
        || !valid_date(&input.entry_date)
        || !(0..=1_000_000_000).contains(&input.units)
        || !asset_reason_ok(&input.reason)
    {
        return Err(bad());
    }
    if input
        .depreciation_month
        .as_ref()
        .is_some_and(|month| !valid_month(month))
    {
        return Err(bad());
    }
    if input
        .usage_evidence
        .as_ref()
        .is_some_and(|evidence| !asset_reason_ok(evidence))
    {
        return Err(bad());
    }
    Ok(())
}

pub fn asset_run_prepare_body(input: &AssetPolicyRunInput) -> Result<String, String> {
    validate_asset_run_prepare(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id,
        "entryDate": input.entry_date,
        "units": input.units,
        "reason": input.reason.trim(),
    });
    let Some(object) = body.as_object_mut() else {
        return Err("Review the depreciation details.".to_owned());
    };
    if let Some(month) = &input.depreciation_month {
        object.insert("depreciationMonth".to_owned(), Value::String(month.clone()));
    }
    if let Some(evidence) = &input.usage_evidence {
        object.insert(
            "usageEvidence".to_owned(),
            Value::String(evidence.trim().to_owned()),
        );
    }
    Ok(body.to_string())
}

pub fn validate_asset_reverse(input: &AssetPolicyReversalInput) -> Result<(), String> {
    if !asset_version_ok(input.expected_version)
        || input.period_id.encode_utf16().count() < 1
        || !valid_date(&input.entry_date)
        || !asset_reason_ok(&input.reason)
    {
        return Err("Review the reversal details.".into());
    }
    Ok(())
}

pub fn asset_reverse_body(input: &AssetPolicyReversalInput) -> Result<String, String> {
    validate_asset_reverse(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "periodId": input.period_id,
        "entryDate": input.entry_date,
    })
    .to_string())
}

fn asset_nonce_ok(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn asset_prepare_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-prepare", &[nonce]))
}

pub fn asset_decision_key(action: &str, nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    let scope = match asset_policy_action(action)? {
        "approve" => "finance-asset-policy-approve",
        _ => "finance-asset-policy-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn asset_run_prepare_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-run-prepare", &[nonce]))
}

pub fn asset_run_decide_key(action: &str, nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    let scope = match asset_run_action(action)? {
        "post" => "finance-asset-policy-run-post",
        _ => "finance-asset-policy-run-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn asset_reverse_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-run-reverse", &[nonce]))
}

pub fn validate_journal_edit(
    input: &JournalDraftInput,
    chart_id: &str,
    currency: &str,
    reason: &str,
    expected_version: i64,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the journal, then correct it again.".into());
    }
    let chart = chart_id.trim();
    if chart.is_empty() || chart.chars().count() > 128 {
        return Err("Choose a chart.".into());
    }
    if input.chart_id.trim() != chart {
        return Err("A correction keeps this journal chart.".into());
    }
    let wanted_currency = currency.trim().to_uppercase();
    if wanted_currency.len() != 3
        || !wanted_currency
            .bytes()
            .all(|byte| byte.is_ascii_alphabetic())
    {
        return Err("A correction keeps this journal currency.".into());
    }
    if !input.currency.trim().eq_ignore_ascii_case(&wanted_currency) {
        return Err("A correction keeps this journal currency.".into());
    }
    if input
        .fx_rate
        .as_ref()
        .is_some_and(|rate| !rate.trim().is_empty())
    {
        return Err("A correction keeps the stored exchange rate.".into());
    }
    let units = reason.trim().encode_utf16().count();
    if !(10..=2000).contains(&units) {
        return Err("Explain the correction in at least 10 characters (at most 2,000).".into());
    }
    validate_journal(input, &input.currency)
}

pub fn journal_edit_body(
    input: &JournalDraftInput,
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_journal_edit(
        input,
        &input.chart_id,
        &input.currency,
        reason,
        expected_version,
    )?;
    Ok(serde_json::json!({
        "chartId": input.chart_id.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "memo": input.memo.trim(),
        "lines": journal_lines_json(input),
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn edit_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-journal-edit", &[nonce]))
}

fn reversed_of(data: &Value, id: &str, key: &str) -> Result<ReversedJournal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed reversed journal".into());
    let text = |field: &str| -> Result<String, FinanceError> {
        req_text(data, field)
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)
    };
    let reversed = ReversedJournal {
        reversal_journal_id: text("reversalJournalId")?,
        reversed_journal_id: text("reversedJournalId")?,
    };
    if reversed.reversed_journal_id != id
        || reversed.reversal_journal_id != format!("reversal-{key}")
    {
        return Err(malformed());
    }
    Ok(reversed)
}

pub fn validate_reverse(
    expected_version: i64,
    period_id: &str,
    entry_date: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the journal, then reverse it again.".into());
    }
    let period = period_id.trim();
    if period.is_empty() || period.chars().count() > 128 {
        return Err("Choose an open period for the reversal.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Choose a valid reversal date.".into());
    }
    Ok(())
}

pub fn reverse_body(
    expected_version: i64,
    period_id: &str,
    entry_date: &str,
    memo: &str,
) -> Result<String, String> {
    validate_reverse(expected_version, period_id, entry_date)?;
    let mut body = serde_json::json!({
        "expectedVersion": expected_version,
        "periodId": period_id.trim(),
        "entryDate": entry_date.trim(),
    });
    let memo = memo.trim();
    if !memo.is_empty() {
        body["memo"] = Value::String(memo.to_owned());
    }
    Ok(body.to_string())
}

pub fn reverse_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-journal-reverse", &[nonce]))
}

fn posted_of(data: &Value, id: &str, expected_version: i64) -> Result<PostedJournal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed posted journal".into());
    let posted = PostedJournal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if posted.id != id || posted.status != "posted" || posted.version != wanted {
        return Err(malformed());
    }
    Ok(posted)
}

pub fn validate_post(expected_version: i64) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the journal, then post it again.".into());
    }
    Ok(())
}

pub fn post_body(expected_version: i64) -> Result<String, String> {
    validate_post(expected_version)?;
    Ok(serde_json::json!({ "expectedVersion": expected_version }).to_string())
}

pub fn post_command_key(id: &str, expected_version: i64) -> String {
    let version = expected_version.to_string();
    wire_command_key("finance-journal-post", &[id, &version])
}

pub fn command_key(id: &str, expected_version: i64) -> String {
    let version = expected_version.to_string();
    wire_command_key("finance-invoice-void", &[id, &version])
}

fn access_of_body(body: &str) -> Option<Access> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    let permissions = context.get("permissions")?.as_array()?;
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    Some(Access {
        read: has("finance.read"),
        write: has("finance.write"),
        approve: has("finance.approve"),
        pay: has("finance.pay"),
        role: req_text(context, "role").filter(|value| !value.is_empty()),
    })
}

fn context_user_id(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    req_text(context, "userId").filter(|value| !value.is_empty())
}

fn data_of(body: &str) -> Result<Value, FinanceError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| FinanceError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| FinanceError::Unavailable("missing data envelope".into()))
}

impl<T: Transport + Send + Sync> FinancePort for HttpFinancePort<T> {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move {
            Ok(self
                .seen
                .lock()
                .map(|slot| slot.clone())
                .unwrap_or_default())
        })
    }

    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        Box::pin(async move { self.invoice_page(cursor) })
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        Box::pin(async move { Ok(self.invoice_by_id(id)?.map(|detail| detail.invoice)) })
    }

    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        Box::pin(async move { self.invoice_by_id(id) })
    }

    fn void_invoice<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, Voided> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid("invoice id is required".into()));
            }
            if !(1..=9_007_199_254_740_990).contains(&expected_version) {
                return Err(FinanceError::Invalid(
                    "refresh the invoice before voiding it".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = serde_json::json!({ "expectedVersion": expected_version }).to_string();
            let suffix = format!("/invoices/{}/void", escape(id));
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let reply = self.post(&suffix, &body, &extra)?;
            voided_of(&data_of(&reply.body)?, id)
        })
    }

    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        Box::pin(async move { self.journal_page(cursor) })
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        Box::pin(async move { Ok(self.journal_by_id(id)?.map(|detail| detail.journal)) })
    }

    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        Box::pin(async move { self.journal_by_id(id) })
    }
    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        Box::pin(async move {
            let reply = self.get("/charts")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| FinanceError::Unavailable("missing chart list".into()))?;
            let mut out = Vec::new();
            for row in rows {
                let chart = chart_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed chart row".into()))?;
                if chart.status == "active" {
                    out.push(chart);
                }
            }
            Ok(out)
        })
    }

    fn list_periods<'a>(&'a self) -> Fut<'a, Vec<PeriodRef>> {
        Box::pin(async move {
            let reply = self.get("/periods")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| FinanceError::Unavailable("missing period list".into()))?;
            let mut out = Vec::new();
            for row in rows {
                let period = period_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed period row".into()))?;
                if period.state == "open" {
                    out.push(period);
                }
            }
            Ok(out)
        })
    }

    fn list_accounts<'a>(&'a self, chart_id: &'a str) -> Fut<'a, Vec<AccountRef>> {
        Box::pin(async move {
            if chart_id.trim().is_empty() {
                return Err(FinanceError::Invalid("chart is required".into()));
            }
            let suffix = format!("/charts/{}/accounts", escape(chart_id.trim()));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("accounts")
                .and_then(Value::as_array)
                .ok_or_else(|| FinanceError::Unavailable("missing account list".into()))?;
            let mut out = Vec::new();
            for row in rows {
                let account = account_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed account row".into()))?;
                if account.status == "active" {
                    out.push(account);
                }
            }
            Ok(out)
        })
    }

    fn create_journal<'a>(
        &'a self,
        input: &'a JournalDraftInput,
        base_currency: &'a str,
        key: &'a str,
    ) -> Fut<'a, CreatedJournal> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = journal_body(input, base_currency).map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let reply = self.post("/journals", &body, &extra)?;
            created_of(&data_of(&reply.body)?)
        })
    }

    fn edit_journal<'a>(
        &'a self,
        id: &'a str,
        input: &'a JournalDraftInput,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, EditedJournal> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = journal_edit_body(input, expected_version, reason)
                .map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let suffix = format!("/journals/{}/edit", escape(id.trim()));
            let reply = self.post(&suffix, &body, &extra)?;
            edited_of(&data_of(&reply.body)?, id.trim(), expected_version)
        })
    }

    fn reverse_journal<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        period_id: &'a str,
        entry_date: &'a str,
        memo: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReversedJournal> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = reverse_body(expected_version, period_id, entry_date, memo)
                .map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let suffix = format!("/journals/{}/reverse", escape(id.trim()));
            let reply = self.post(&suffix, &body, &extra)?;
            reversed_of(&data_of(&reply.body)?, id.trim(), key)
        })
    }

    fn post_journal<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PostedJournal> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(FinanceError::Invalid("journal id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = post_body(expected_version).map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let suffix = format!("/journals/{}/post", escape(id.trim()));
            let reply = self.post(&suffix, &body, &extra)?;
            posted_of(&data_of(&reply.body)?, id.trim(), expected_version)
        })
    }

    fn list_bank_transactions<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, BankPage> {
        Box::pin(async move { self.bank_page(cursor) })
    }

    fn get_bank_match<'a>(&'a self, id: &'a str) -> Fut<'a, BankMatch> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(FinanceError::Invalid(
                    "bank transaction id is required".into(),
                ));
            }
            self.bank_match(id)
        })
    }

    fn reconcile_bank<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        matched_id: &'a str,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, Reconciled> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(FinanceError::Invalid(
                    "bank transaction id is required".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = reconcile_body(expected_version, matched_id, proof)
                .map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let suffix = format!("/bank/transactions/{}/reconcile", escape(id.trim()));
            let reply = self.post(&suffix, &body, &extra)?;
            reconciled_of(
                &data_of(&reply.body)?,
                id.trim(),
                expected_version,
                matched_id.trim(),
            )
        })
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, RefundPage> {
        Box::pin(async move { self.refund_page() })
    }

    fn get_refund_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundDetail>> {
        Box::pin(async move { self.refund_by_id(id) })
    }

    fn approve_refund<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        beneficiary_name: &'a str,
        beneficiary_account: &'a str,
        key: &'a str,
    ) -> Fut<'a, ApprovedRefund> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(FinanceError::Invalid("refund id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(FinanceError::Invalid("idempotency key is required".into()));
            }
            let body = approve_body(
                expected_version,
                reason,
                beneficiary_name,
                beneficiary_account,
            )
            .map_err(FinanceError::Invalid)?;
            let extra = [
                ("content-type".to_owned(), "application/json".to_owned()),
                ("idempotency-key".to_owned(), key.to_owned()),
            ];
            let suffix = format!("/refunds/{}/approve", escape(id.trim()));
            let reply = self.post(&suffix, &body, &extra)?;
            approved_of(&data_of(&reply.body)?, id.trim(), expected_version)
        })
    }

    fn get_refund_payout_context<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundPayoutContext>> {
        Box::pin(async move { self.refund_payout_by_id(id) })
    }

    fn prepare_refund_instruction<'a>(
        &'a self,
        id: &'a str,
        input: &'a RefundInstructionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedRefundInstruction> {
        Box::pin(async move { self.refund_prepare(id, input, key) })
    }

    fn get_refund_confirm_context<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<RefundConfirmContext>> {
        Box::pin(async move { self.refund_confirm_by_id(id) })
    }

    fn export_refund_instructions<'a>(
        &'a self,
        items: &'a [RefundExportItem],
        key: &'a str,
    ) -> Fut<'a, RefundExport> {
        Box::pin(async move { self.refund_export(items, key) })
    }

    fn confirm_refund_instruction<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        bank_transaction_id: &'a str,
        bank_version: i64,
        period_id: &'a str,
        bank_reference: &'a str,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ConfirmedRefund> {
        Box::pin(async move {
            self.refund_confirm(
                id,
                expected_version,
                bank_transaction_id,
                bank_version,
                period_id,
                bank_reference,
                evidence,
                key,
            )
        })
    }

    fn record_refund_exception<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        outcome: &'a str,
        evidence: &'a str,
        key: &'a str,
    ) -> Fut<'a, ExceptedRefund> {
        Box::pin(async move {
            self.refund_exception(id, expected_version, outcome, evidence, key)
        })
    }

    fn list_payments<'a>(&'a self) -> Fut<'a, PaymentPage> {
        Box::pin(async move { self.payment_page() })
    }

    fn get_payment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PaymentDetail>> {
        Box::pin(async move { self.payment_by_id(id) })
    }

    fn approve_payment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedPayment> {
        Box::pin(async move { self.payment_decision(id, expected_version, proof, key, true) })
    }

    fn release_payment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        proof: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedPayment> {
        Box::pin(async move { self.payment_decision(id, expected_version, proof, key, false) })
    }

    fn get_book_workspace<'a>(&'a self) -> Fut<'a, BookWorkspace> {
        Box::pin(async move { self.book_workspace() })
    }

    fn create_book_rule<'a>(
        &'a self,
        input: &'a BookRulePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBookRule> {
        Box::pin(async move { self.create_book(input, key) })
    }

    fn create_dimension<'a>(
        &'a self,
        input: &'a DimensionCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedDimension> {
        Box::pin(async move { self.dimension_create(input, key) })
    }

    fn approve_book_rule<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookRule> {
        Box::pin(async move { self.book_decision(id, expected_version, reason, key, true) })
    }

    fn reject_book_rule<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookRule> {
        Box::pin(async move { self.book_decision(id, expected_version, reason, key, false) })
    }

    fn list_due_drafts<'a>(&'a self) -> Fut<'a, DueDraftPage> {
        Box::pin(async move { self.due_page() })
    }

    fn schedule_due_draft<'a>(
        &'a self,
        input: &'a DueDraftScheduleInput,
        key: &'a str,
    ) -> Fut<'a, ScheduledDueDraft> {
        Box::pin(async move { self.schedule_due(input, key) })
    }

    fn retry_due_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedDueDraft> {
        Box::pin(async move { self.due_decision(id, expected_version, reason, key, true) })
    }

    fn cancel_due_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedDueDraft> {
        Box::pin(async move { self.due_decision(id, expected_version, reason, key, false) })
    }

    fn list_book_adjustments<'a>(&'a self) -> Fut<'a, BookAdjustmentPage> {
        Box::pin(async move { self.adjustment_page() })
    }

    fn create_book_adjustment<'a>(
        &'a self,
        input: &'a BookAdjustmentPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBookAdjustment> {
        Box::pin(async move { self.create_adjustment(input, key) })
    }

    fn post_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookAdjustment> {
        Box::pin(async move { self.adjustment_decision(id, expected_version, reason, key, true) })
    }

    fn reject_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBookAdjustment> {
        Box::pin(async move { self.adjustment_decision(id, expected_version, reason, key, false) })
    }

    fn reverse_book_adjustment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        period_id: &'a str,
        entry_date: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReversedBookAdjustment> {
        Box::pin(async move {
            self.reverse_adjustment(id, expected_version, reason, period_id, entry_date, key)
        })
    }

    fn get_accrual_workspace<'a>(&'a self) -> Fut<'a, AccrualWorkspace> {
        Box::pin(async move { self.accrual_workspace() })
    }

    fn create_accrual<'a>(
        &'a self,
        input: &'a AccrualScheduleInput,
        key: &'a str,
    ) -> Fut<'a, CreatedAccrual> {
        Box::pin(async move { self.create_accrual(input, key) })
    }

    fn approve_accrual<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccrual> {
        Box::pin(async move { self.accrual_decision(id, expected_version, reason, key, true) })
    }

    fn cancel_accrual<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccrual> {
        Box::pin(async move { self.accrual_decision(id, expected_version, reason, key, false) })
    }

    fn prepare_accrual_run<'a>(
        &'a self,
        schedule_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, PreparedAccrualRun> {
        Box::pin(async move { self.prepare_run(schedule_id, key) })
    }

    fn post_accrual_run<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PostedAccrualRun> {
        Box::pin(async move { self.post_run(id, expected_version, reason, key) })
    }

    fn get_year_closing_workspace<'a>(
        &'a self,
        chart_id: &'a str,
    ) -> Fut<'a, YearClosingWorkspace> {
        Box::pin(async move { self.year_workspace(chart_id) })
    }

    fn prepare_year_closing<'a>(
        &'a self,
        input: &'a YearClosingPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedYearClosing> {
        Box::pin(async move { self.year_prepare(input, key) })
    }

    fn decide_year_closing<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedYearClosing> {
        Box::pin(async move { self.year_decide(id, action, expected_version, reason, key) })
    }

    fn get_accounting_profile_workspace<'a>(&'a self) -> Fut<'a, AccountingProfileWorkspace> {
        Box::pin(async move { self.profile_workspace_load() })
    }

    fn prepare_accounting_profile<'a>(
        &'a self,
        input: &'a AccountingProfilePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAccountingProfile> {
        Box::pin(async move { self.profile_prepare_call(input, key) })
    }

    fn decide_accounting_profile<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAccountingProfile> {
        Box::pin(async move {
            self.profile_decide_call(id, action, expected_version, reason, key)
        })
    }

    fn list_periods_all<'a>(&'a self) -> Fut<'a, PeriodPage> {
        Box::pin(async move { self.periods_all_page() })
    }

    fn get_period_close_workspace<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, PeriodCloseWorkspace> {
        Box::pin(async move { self.period_close_workspace_load(id) })
    }

    fn create_period<'a>(
        &'a self,
        input: &'a PeriodCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedPeriod> {
        Box::pin(async move { self.period_create_call(input, key) })
    }

    fn begin_period_close<'a>(
        &'a self,
        id: &'a str,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        Box::pin(async move { self.period_begin_call(id, key) })
    }

    fn cancel_period_close<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        Box::pin(async move {
            self.period_cancel_call(id, expected_version, reason, key)
        })
    }

    fn close_period<'a>(
        &'a self,
        id: &'a str,
        proof: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        Box::pin(async move {
            self.period_proof_call(id, proof, expected_version, key, true)
        })
    }

    fn reopen_period<'a>(
        &'a self,
        id: &'a str,
        proof: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, PeriodCloseResult> {
        Box::pin(async move {
            self.period_proof_call(id, proof, expected_version, key, false)
        })
    }

    fn get_engine_workspace<'a>(&'a self) -> Fut<'a, EngineWorkspace> {
        Box::pin(async move { self.engine_workspace_load() })
    }

    fn get_calc_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CalcDetail>> {
        Box::pin(async move { self.calc_detail_load(id) })
    }

    fn decide_calc<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedCalc> {
        Box::pin(async move { self.calc_decide_call(id, action, expected_version, reason, key) })
    }

    fn get_asset_policy_workspace<'a>(&'a self) -> Fut<'a, AssetPolicyWorkspace> {
        Box::pin(async move { self.asset_workspace_load() })
    }

    fn prepare_asset_policy<'a>(
        &'a self,
        input: &'a AssetPolicyPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAssetPolicy> {
        Box::pin(async move { self.asset_prepare_call(input, key) })
    }

    fn decide_asset_policy<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAssetPolicy> {
        Box::pin(async move {
            self.asset_policy_decide_call(id, action, expected_version, reason, key)
        })
    }

    fn prepare_asset_run<'a>(
        &'a self,
        policy_id: &'a str,
        input: &'a AssetPolicyRunInput,
        key: &'a str,
    ) -> Fut<'a, PreparedAssetPolicyRun> {
        Box::pin(async move { self.asset_run_prepare_call(policy_id, input, key) })
    }

    fn decide_asset_run<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedAssetPolicyRun> {
        Box::pin(async move {
            self.asset_run_decide_call(id, action, expected_version, reason, key)
        })
    }

    fn reverse_asset_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a AssetPolicyReversalInput,
        key: &'a str,
    ) -> Fut<'a, ReversedAssetPolicyRun> {
        Box::pin(async move { self.asset_reverse_call(id, input, key) })
    }
}

#[cfg(test)]
mod detail_tests {
    use super::*;

    fn data(body: &str) -> Value {
        data_of(body).expect("envelope")
    }

    #[test]
    fn access_parses_envelope_permissions_exactly() {
        let full = access_of_body(
            r#"{"data":{},"context":{"role":"accountant","permissions":["finance.read","finance.write","finance.approve","other.read"]}}"#,
        )
        .expect("access");
        assert!(full.read && full.write && full.approve && full.can_approve());
        assert_eq!(full.role.as_deref(), Some("accountant"));
        let viewer = access_of_body(
            r#"{"data":{},"context":{"role":"viewer","permissions":["finance.read"]}}"#,
        )
        .expect("access");
        assert!(viewer.read && !viewer.write && !viewer.can_approve());
        let approver = access_of_body(
            r#"{"data":{},"context":{"role":"reviewer","permissions":["finance.read","finance.approve"]}}"#,
        )
        .expect("access");
        assert!(
            approver.read && !approver.write && approver.approve && approver.can_approve()
        );
        let padded = access_of_body(r#"{"data":{},"context":{"permissions":["finance.read "]}}"#)
            .expect("access");
        assert!(!padded.read);
        assert_eq!(access_of_body(r#"{"data":{},"context":{}}"#), None);
        assert_eq!(
            access_of_body(r#"{"data":{},"context":{"permissions":"finance.read"}}"#),
            None
        );
        assert_eq!(access_of_body(r#"{"data":{}}"#), None);
        assert_eq!(access_of_body("not json"), None);
    }

    #[test]
    fn parses_lines_totals_and_balance() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","code":"1000","name":"Cash","description":"In","debit_minor":10000,"credit_minor":0},{"account_id":"sales","code":"4000","name":"Sales","description":"","debit_minor":0,"credit_minor":10000}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.lines.len(), 2);
        assert_eq!(detail.lines[0].account_code, "1000");
        assert_eq!(detail.debit_total, 10_000);
        assert_eq!(detail.credit_total, 10_000);
        assert!(detail.balanced());
        assert_eq!(detail.gap_minor(), 0);
    }

    #[test]
    fn legacy_lines_without_credit_stay_unbalanced() {
        let no_account = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":10000},{"debit_minor":2345}]},"context":{}}"#;
        assert!(journal_detail_of(&data(no_account), "j1").is_err());
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","debit_minor":10000},{"account_id":"sales","debit_minor":2345}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.journal.total_minor, 12_345);
        assert_eq!(detail.credit_total, 0);
        assert!(!detail.balanced());
        assert_eq!(detail.gap_minor(), 12_345);
        let wrong_type = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","code":1000,"debit_minor":10000,"credit_minor":10000}]},"context":{}}"#;
        assert!(journal_detail_of(&data(wrong_type), "j1").is_err());
        let empty_account = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"","debit_minor":10000,"credit_minor":10000}]},"context":{}}"#;
        assert!(journal_detail_of(&data(empty_account), "j1").is_err());
    }

    #[test]
    fn negative_credit_is_malformed() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":5,"credit_minor":-1}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
    }

    #[test]
    fn id_mismatch_is_malformed() {
        let body = r#"{"data":{"journal":{"id":"other","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":5}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
    }

    #[test]
    fn parses_invoice_detail_row() {
        let body = r#"{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":500,"currency":"THB","status":"draft","version":3,"kind":"receivable","source_type":"standalone"}"#;
        let row: Value = serde_json::from_str(body).expect("row");
        let detail = invoice_detail_of(&row, "inv1").expect("detail");
        assert_eq!(detail.invoice.id, "inv1");
        assert_eq!(detail.version, 3);
        assert_eq!(detail.kind, "receivable");
        assert_eq!(detail.source_type, "standalone");
    }

    #[test]
    fn invoice_detail_without_version_is_malformed() {
        let body = r#"{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":500,"currency":"THB","status":"draft","kind":"receivable"}"#;
        let row: Value = serde_json::from_str(body).expect("row");
        assert!(invoice_detail_of(&row, "inv1").is_err());
        assert!(invoice_detail_of(&row, "other").is_err());
    }

    #[test]
    fn parses_voided_result_and_rejects_mismatch() {
        let body = r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#;
        let voided = voided_of(&data(body), "inv1").expect("voided");
        assert_eq!(voided.version, 4);
        assert!(voided_of(&data(body), "other").is_err());
        let wrong = r#"{"data":{"id":"inv1","status":"draft","version":4},"context":{}}"#;
        assert!(voided_of(&data(wrong), "inv1").is_err());
    }

    #[test]
    fn command_key_is_server_shaped() {
        let key = command_key("inv/1 x", 3);
        assert!(valid_command_key(&key));
        assert_eq!(key, command_key("inv/1 x", 3));
        assert_ne!(key, command_key("inv-1-x", 3));
        assert_ne!(key, command_key("inv/1 x", 4));
        let prefix = "a".repeat(200);
        assert_ne!(
            command_key(&format!("{prefix}b"), 3),
            command_key(&format!("{prefix}c"), 3)
        );
    }

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn void_posts_expected_version_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = command_key("inv1", 3);
        let voided = run(port.void_invoice("inv1", 3, &key)).expect("voided");
        assert_eq!(voided.status, "voided");
        assert_eq!(voided.version, 4);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/invoices/inv1/void"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":3}"#);
        assert_eq!(calls[0].2, key);
    }

    struct FakeH {
        seen: std::sync::Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl Transport for FakeH {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
        }

        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(headers.to_vec());
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#
                    .to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn head<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .next()
    }

    fn head_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .count()
    }

    #[test]
    fn post_carries_own_company_and_branch_only() {
        let seen_a = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port_a = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![("x-erpx-context-company".to_owned(), "stale".to_owned())],
            FakeH {
                seen: seen_a.clone(),
            },
        )
        .with_context(
            erpx_client::Context::new(
                "co-a",
                "asg-a",
                1,
                1,
                Some("bkk".to_owned()),
                Some("fin".to_owned()),
            )
            .expect("context a"),
        );
        let seen_b = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port_b = HttpFinancePort::new(
            "http://bank.test",
            "northstar",
            Vec::new(),
            FakeH {
                seen: seen_b.clone(),
            },
        )
        .with_context(
            erpx_client::Context::new("co-b", "asg-b", 2, 2, Some("hkt".to_owned()), None)
                .expect("context b"),
        );
        run(port_a.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void a");
        run(port_b.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void b");
        let a = seen_a.lock().expect("lock a");
        let b = seen_b.lock().expect("lock b");
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        assert_eq!(head_count(&a[0], "x-erpx-context-company"), 1);
        assert_eq!(head(&a[0], "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head(&a[0], "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(head(&a[0], "x-erpx-workspace-department"), Some("fin"));
        assert_eq!(head(&a[0], "x-erpx-context-revision"), Some("1"));
        assert_eq!(head(&a[0], "x-erpx-context-assignment-version"), Some("1"));
        assert_eq!(head_count(&b[0], "x-erpx-context-company"), 1);
        assert_eq!(head(&b[0], "x-erpx-context-company"), Some("co-b"));
        assert_eq!(head(&b[0], "x-erpx-workspace-branch"), Some("hkt"));
        assert_eq!(head(&b[0], "x-erpx-workspace-department"), None);
        assert_eq!(head(&b[0], "x-erpx-context-revision"), Some("2"));
    }

    #[test]
    fn void_denied_surfaces_as_forbidden() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let error = run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect_err("denied");
        assert_eq!(error, FinanceError::Forbidden("No access.".to_owned()));
    }

    #[test]
    fn void_rejects_stale_version_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let error =
            run(port.void_invoice("inv1", 0, &command_key("inv1", 0))).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(port.void_invoice(
            "inv1",
            9_007_199_254_740_991,
            &command_key("inv1", 9_007_199_254_740_991),
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    fn draft_input() -> JournalDraftInput {
        JournalDraftInput {
            chart_id: "chart-1".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-01-15".to_owned(),
            currency: "thb".to_owned(),
            fx_rate: None,
            memo: "Opening correction".to_owned(),
            lines: vec![
                JournalLineDraft {
                    account_id: "acct-cash".to_owned(),
                    description: "In".to_owned(),
                    debit_minor: 10_000,
                    credit_minor: 0,
                },
                JournalLineDraft {
                    account_id: "acct-sales".to_owned(),
                    description: String::new(),
                    debit_minor: 0,
                    credit_minor: 10_000,
                },
            ],
        }
    }

    #[test]
    fn parse_minor_is_exact() {
        assert_eq!(parse_minor("0"), Some(0));
        assert_eq!(parse_minor("7"), Some(700));
        assert_eq!(parse_minor("7.5"), Some(750));
        assert_eq!(parse_minor(" 7.50 "), Some(750));
        assert_eq!(parse_minor("12.05"), Some(1205));
        assert_eq!(parse_minor("90071992547409.91"), Some(MAX_MINOR));
        assert_eq!(parse_minor("90071992547409.92"), None);
        assert_eq!(parse_minor("1.234"), None);
        assert_eq!(parse_minor("1."), None);
        assert_eq!(parse_minor(".5"), None);
        assert_eq!(parse_minor("-1"), None);
        assert_eq!(parse_minor("1,000"), None);
        assert_eq!(parse_minor(""), None);
        assert_eq!(parse_minor("99999999999999999999"), None);
    }

    #[test]
    fn minor_text_is_canonical() {
        assert_eq!(minor_text(0), "0.00");
        assert_eq!(minor_text(5), "0.05");
        assert_eq!(minor_text(750), "7.50");
        assert_eq!(minor_text(1205), "12.05");
    }

    #[test]
    fn fx_micros_are_exact() {
        assert_eq!(parse_fx_micros("1"), Some(1_000_000));
        assert_eq!(parse_fx_micros("0.5"), Some(500_000));
        assert_eq!(parse_fx_micros("31.25"), Some(31_250_000));
        assert_eq!(parse_fx_micros("0.000001"), Some(1));
        assert_eq!(parse_fx_micros("0"), None);
        assert_eq!(parse_fx_micros("0.0000001"), None);
        assert_eq!(parse_fx_micros("1000001"), None);
    }

    #[test]
    fn valid_date_uses_real_calendar() {
        assert!(valid_date("2024-02-29"));
        assert!(valid_date("2026-01-15"));
        assert!(!valid_date("2023-02-29"));
        assert!(!valid_date("2026-13-01"));
        assert!(!valid_date("2026-1-5"));
        assert!(!valid_date("15/01/2026"));
    }

    #[test]
    fn journal_body_is_balanced_wire_shape() {
        let body = journal_body(&draft_input(), "THB").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["chartId"], "chart-1");
        assert_eq!(value["periodId"], "period-1");
        assert_eq!(value["entryDate"], "2026-01-15");
        assert_eq!(value["currency"], "THB");
        assert_eq!(value["memo"], "Opening correction");
        assert_eq!(value["lines"][0]["debit"], "100.00");
        assert_eq!(value["lines"][0]["credit"], "0.00");
        assert_eq!(value["lines"][0]["description"], "In");
        assert_eq!(value["lines"][1]["credit"], "100.00");
        assert!(value.get("description").is_none());
        assert!(value.get("fxRate").is_none());
        assert!(value.get("sourceType").is_none());
    }

    #[test]
    fn journal_body_rejects_unbalanced_and_both_sides() {
        let mut open = draft_input();
        open.lines[1].credit_minor = 9_999;
        assert!(journal_body(&open, "THB").is_err());
        let mut both = draft_input();
        both.lines[0].credit_minor = 100;
        both.lines[1].credit_minor = 9_900;
        assert!(journal_body(&both, "THB").is_err());
        let mut single = draft_input();
        single.lines.truncate(1);
        assert!(journal_body(&single, "THB").is_err());
    }

    #[test]
    fn journal_body_requires_fx_for_foreign_currency() {
        let mut foreign = draft_input();
        foreign.currency = "USD".to_owned();
        assert!(journal_body(&foreign, "THB").is_err());
        foreign.fx_rate = Some("31.2500".to_owned());
        let body = journal_body(&foreign, "THB").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["fxRate"], "31.25");
    }

    #[test]
    fn created_parses_and_rejects_split_totals() {
        let body = r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"},"context":{}}"#;
        let created = created_of(&data(body)).expect("created");
        assert_eq!(created.number, "J-1");
        assert_eq!(created.debit_minor, 10_000);
        let split = r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"99.99","baseCurrency":"THB"},"context":{}}"#;
        assert!(created_of(&data(split)).is_err());
        let stale = r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":0,"debit":"100.00","credit":"100.00","baseCurrency":"THB"},"context":{}}"#;
        assert!(created_of(&data(stale)).is_err());
    }

    #[test]
    fn create_key_uses_nonce_shape() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let key = create_key(nonce).expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(key, create_key(nonce).expect("key"));
        assert_ne!(
            key,
            create_key("fedcba9876543210fedcba9876543210").expect("key")
        );
        assert_eq!(create_key("short"), None);
        assert_eq!(create_key("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"), None);
    }

    struct GetFake {
        status: u16,
        body: String,
    }

    impl Transport for GetFake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    #[test]
    fn create_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_journal(&draft_input(), "THB", &key)).expect("created");
        assert_eq!(created.status, "draft");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/journals"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["lines"][0]["debit"], "100.00");
        assert_eq!(sent["lines"][1]["credit"], "100.00");
    }

    #[test]
    fn create_rejects_unbalanced_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let mut open = draft_input();
        open.lines[1].credit_minor = 1;
        let key = create_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.create_journal(&open, "THB", &key)).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn detail_basis_fields_parse() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB","version":3,"chart_id":"chart-1","period_id":"period-1","entry_date":"2026-01-15","source_type":"manual","source_id":null,"is_opening":0,"fx_rate_micros":1000000},"lines":[{"account_id":"cash","debit_minor":10000,"credit_minor":0},{"account_id":"sales","debit_minor":0,"credit_minor":10000}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.version, Some(3));
        assert_eq!(detail.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(detail.period_id.as_deref(), Some("period-1"));
        assert_eq!(detail.entry_date.as_deref(), Some("2026-01-15"));
        assert_eq!(detail.source_type.as_deref(), Some("manual"));
        assert_eq!(detail.source_id, None);
        assert_eq!(detail.is_opening, Some(false));
        assert_eq!(detail.fx_rate_micros, Some(1_000_000));
    }

    #[test]
    fn detail_basis_wrong_type_is_malformed() {
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB","version":"3"},"lines":[{"debit_minor":5}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
        let absent = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB"},"lines":[{"account_id":"cash","debit_minor":5}]},"context":{}}"#;
        let detail = journal_detail_of(&data(absent), "j1").expect("detail");
        assert_eq!(detail.version, None);
        assert_eq!(detail.chart_id, None);
        assert_eq!(detail.is_opening, None);
    }

    #[test]
    fn edit_body_is_strict_wire_shape() {
        let body =
            journal_edit_body(&draft_input(), 3, "  Correct a typo in the memo  ").expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["chartId"], "chart-1");
        assert_eq!(value["currency"], "THB");
        assert_eq!(value["expectedVersion"], 3);
        assert_eq!(value["reason"], "Correct a typo in the memo");
        assert_eq!(value["lines"][0]["debit"], "100.00");
        assert!(value.get("fxRate").is_none());
        assert!(value.get("sourceType").is_none());
        let keys: Vec<&str> = value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys.len(), 8, "{keys:?}");
    }

    #[test]
    fn validate_edit_rejects_reason_book_and_rate_changes() {
        let input = draft_input();
        assert!(validate_journal_edit(&input, "chart-1", "THB", "short", 1).is_err());
        assert!(validate_journal_edit(&input, "other", "THB", "A long enough reason", 1).is_err());
        assert!(
            validate_journal_edit(&input, "chart-1", "USD", "A long enough reason", 1).is_err()
        );
        assert!(
            validate_journal_edit(&input, "chart-1", "THB", "A long enough reason", 0).is_err()
        );
        let mut rated = draft_input();
        rated.fx_rate = Some("31.25".to_owned());
        let err = validate_journal_edit(&rated, "chart-1", "THB", "A long enough reason", 1)
            .expect_err("fx");
        assert!(err.contains("stored exchange rate"), "{err}");
        assert!(validate_journal_edit(&input, "chart-1", "THB", "A long enough reason", 1).is_ok());
    }

    #[test]
    fn edited_parses_and_rejects_mismatch() {
        let body = r#"{"data":{"id":"j1","status":"draft","version":4},"context":{}}"#;
        let edited = edited_of(&data(body), "j1", 3).expect("edited");
        assert_eq!(edited.version, 4);
        assert!(edited_of(&data(body), "other", 3).is_err());
        assert!(edited_of(&data(body), "j1", 2).is_err());
        let posted = r#"{"data":{"id":"j1","status":"posted","version":4},"context":{}}"#;
        assert!(edited_of(&data(posted), "j1", 3).is_err());
    }

    #[test]
    fn edit_posts_to_edit_route_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"journal-1","status":"draft","version":4},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = edit_key("0123456789abcdef0123456789abcdef").expect("key");
        let edited = run(port.edit_journal(
            "journal-1",
            &draft_input(),
            3,
            "Correct a typo in the memo",
            &key,
        ))
        .expect("edited");
        assert_eq!(edited.version, 4);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/journals/journal-1/edit"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["expectedVersion"], 3);
    }

    #[test]
    fn chart_and_period_lists_keep_only_usable_rows() {
        let charts = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":[{"id":"c1","name":"Main","base_currency":"THB","status":"active"},{"id":"c2","name":"Old","base_currency":"THB","status":"archived"}],"context":{}}"#
                    .to_owned(),
            },
        );
        let list = run(charts.list_charts()).expect("charts");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "c1");
        let periods = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":[{"id":"p1","name":"Jan","start_date":"2026-01-01","end_date":"2026-01-31","state":"open"},{"id":"p2","name":"Dec","start_date":"2025-12-01","end_date":"2025-12-31","state":"closed"}],"context":{}}"#
                    .to_owned(),
            },
        );
        let list = run(periods.list_periods()).expect("periods");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "p1");
    }

    #[test]
    fn account_list_reads_envelope_and_keeps_active() {
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":{"chart":{"id":"c1"},"accounts":[{"id":"a1","code":"1000","name":"Cash","status":"active","currency":null},{"id":"a2","code":"2000","name":"Old","status":"inactive","currency":"THB"}],"periods":[]},"context":{}}"#
                    .to_owned(),
            },
        );
        let list = run(port.list_accounts("c1")).expect("accounts");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].code, "1000");
        assert_eq!(list[0].currency, None);
    }

    fn bank_txn_json() -> Value {
        serde_json::json!({
            "id": "bt1",
            "statement_id": "st1",
            "transaction_date": "2026-01-15",
            "external_id": "EXT-9",
            "description": "Refund",
            "amount_minor": -5000,
            "currency": "THB",
            "match_status": "unmatched",
            "matched_type": null,
            "matched_id": null,
            "version": 2,
            "bank_account": "bank-1",
            "statement_number": "S-1",
            "page_key": "2026-01-15"
        })
    }

    #[test]
    fn bank_txn_parses_signed_amount_and_version() {
        let txn = bank_txn_of(&bank_txn_json()).expect("txn");
        assert_eq!(txn.id, "bt1");
        assert_eq!(txn.amount_minor, -5000);
        assert_eq!(txn.version, 2);
        assert_eq!(txn.bank_account, "bank-1");
        let mut no_version = bank_txn_json();
        no_version["version"] = serde_json::json!(0);
        assert!(bank_txn_of(&no_version).is_none());
        let mut no_amount = bank_txn_json();
        no_amount["amount_minor"] = serde_json::json!("-5000");
        assert!(bank_txn_of(&no_amount).is_none());
    }

    #[test]
    fn payment_candidate_parses_withheld_and_rejects_bad_rows() {
        let row = serde_json::json!({
            "id": "pay1",
            "payment_number": "P-1",
            "kind": "payment",
            "status": "released",
            "payment_date": "2026-01-14",
            "amount_minor": 6000,
            "withheld_minor": 1000,
            "currency": "THB",
            "bank_account": "bank-1"
        });
        let candidate = payment_candidate_of(&row).expect("candidate");
        assert_eq!(candidate.withheld_minor, 1000);
        assert_eq!(candidate.bank_account.as_deref(), Some("bank-1"));
        let mut legacy = row.clone();
        legacy["withheld_minor"] = Value::Null;
        legacy["bank_account"] = Value::Null;
        let candidate = payment_candidate_of(&legacy).expect("legacy candidate");
        assert_eq!(candidate.withheld_minor, 0);
        assert_eq!(candidate.bank_account, None);
        let mut bad_withheld = row.clone();
        bad_withheld["withheld_minor"] = serde_json::json!(6000);
        assert!(payment_candidate_of(&bad_withheld).is_err());
        let mut zero_amount = row;
        zero_amount["amount_minor"] = serde_json::json!(0);
        assert!(payment_candidate_of(&zero_amount).is_err());
    }

    #[test]
    fn bank_match_requires_selected_id() {
        let body = serde_json::json!({
            "selectedTransaction": bank_txn_json(),
            "payments": [{
                "id": "pay1",
                "payment_number": "P-1",
                "kind": "receipt",
                "status": "settled",
                "payment_date": "2026-01-14",
                "amount_minor": 5000,
                "withheld_minor": 0,
                "currency": "THB",
                "bank_account": "bank-1"
            }]
        });
        let found = bank_match_of(&body, "bt1").expect("match");
        assert_eq!(found.selected.id, "bt1");
        assert_eq!(found.payments.len(), 1);
        assert!(bank_match_of(&body, "other").is_err());
        let missing = serde_json::json!({"selectedTransaction": null, "payments": []});
        assert!(bank_match_of(&missing, "bt1").is_err());
    }

    #[test]
    fn reconciled_parses_and_rejects_mismatch() {
        let body = r#"{"id":"bt1","status":"matched","version":3,"matchedType":"payment","matchedId":"pay1"}"#;
        let parsed: Value = serde_json::from_str(body).expect("json");
        let done = reconciled_of(&parsed, "bt1", 2, "pay1").expect("reconciled");
        assert_eq!(done.version, 3);
        assert!(reconciled_of(&parsed, "bt1", 2, "pay2").is_err());
        assert!(reconciled_of(&parsed, "bt1", 3, "pay1").is_err());
        assert!(reconciled_of(&parsed, "other", 2, "pay1").is_err());
        let open = r#"{"id":"bt1","status":"unmatched","version":3,"matchedType":"payment","matchedId":"pay1"}"#;
        let parsed: Value = serde_json::from_str(open).expect("json");
        assert!(reconciled_of(&parsed, "bt1", 2, "pay1").is_err());
    }

    #[test]
    fn reconcile_body_is_strict_wire_shape() {
        let body = reconcile_body(2, " pay1 ", " Statement S-1 checked ").expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 2,
                "matchedType": "payment",
                "matchedId": "pay1",
                "proof": "Statement S-1 checked"
            })
        );
        assert!(reconcile_body(0, "pay1", "evidence").is_err());
        assert!(reconcile_body(2, " ", "evidence").is_err());
        assert!(reconcile_body(2, "pay1", "  ").is_err());
    }

    #[test]
    fn reconcile_key_uses_nonce_shape() {
        let key = reconcile_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(
            key,
            reconcile_key("0123456789abcdef0123456789abcdef").expect("key")
        );
        assert_ne!(
            key,
            reconcile_key("fedcba9876543210fedcba9876543210").expect("key")
        );
        assert_eq!(reconcile_key("short"), None);
    }

    #[test]
    fn bank_page_reads_unmatched_view_and_cursor() {
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":{"transactions":[{"id":"bt1","transaction_date":"2026-01-15","external_id":"EXT-9","description":"Refund","amount_minor":-5000,"currency":"THB","match_status":"unmatched","version":2,"bank_account":"bank-1","statement_number":"S-1"}],"transactionPage":{"items":[],"nextCursor":"cur-2","previousCursor":null,"hasMore":true},"payments":[],"selectedTransaction":null},"context":{}}"#
                    .to_owned(),
            },
        );
        let page = run(port.list_bank_transactions(None)).expect("bank page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].amount_minor, -5000);
        assert_eq!(page.next_cursor.as_deref(), Some("cur-2"));
    }

    #[test]
    fn reconcile_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"bt1","status":"matched","version":3,"matchedType":"payment","matchedId":"pay1"},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = reconcile_key("0123456789abcdef0123456789abcdef").expect("key");
        let done = run(port.reconcile_bank("bt1", 2, "pay1", "Statement S-1 checked", &key))
            .expect("reconciled");
        assert_eq!(done.status, "matched");
        assert_eq!(done.version, 3);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .0
                .ends_with("/finance/bank/transactions/bt1/reconcile")
        );
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["matchedType"], "payment");
        assert_eq!(sent["matchedId"], "pay1");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn reconcile_denied_surfaces_as_forbidden() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let key = reconcile_key("0123456789abcdef0123456789abcdef").expect("key");
        let error =
            run(port.reconcile_bank("bt1", 2, "pay1", "evidence", &key)).expect_err("denied");
        assert_eq!(error, FinanceError::Forbidden("No access.".to_owned()));
    }

    #[test]
    fn reconcile_rejects_stale_version_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = reconcile_key("0123456789abcdef0123456789abcdef").expect("key");
        let error =
            run(port.reconcile_bank("bt1", 0, "pay1", "evidence", &key)).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn reversed_parses_and_rejects_mismatch() {
        let key = reverse_key("0123456789abcdef0123456789abcdef").expect("key");
        let body = format!(r#"{{"reversalJournalId":"reversal-{key}","reversedJournalId":"j1"}}"#);
        let parsed: Value = serde_json::from_str(&body).expect("json");
        let done = reversed_of(&parsed, "j1", &key).expect("reversed");
        assert_eq!(done.reversed_journal_id, "j1");
        assert_eq!(done.reversal_journal_id, format!("reversal-{key}"));
        assert!(reversed_of(&parsed, "other", &key).is_err());
        assert!(reversed_of(&parsed, "j1", "another-key").is_err());
        let foreign = r#"{"reversalJournalId":"reversal-other","reversedJournalId":"j1"}"#;
        let parsed: Value = serde_json::from_str(foreign).expect("json");
        assert!(reversed_of(&parsed, "j1", &key).is_err());
    }

    #[test]
    fn reverse_body_is_strict_wire_shape() {
        let body =
            reverse_body(3, " period-2 ", "2026-02-01", " Correction posted ").expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 3,
                "periodId": "period-2",
                "entryDate": "2026-02-01",
                "memo": "Correction posted"
            })
        );
        let bare = reverse_body(3, "period-2", "2026-02-01", "  ").expect("body");
        let sent: Value = serde_json::from_str(&bare).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({"expectedVersion": 3, "periodId": "period-2", "entryDate": "2026-02-01"})
        );
        assert!(reverse_body(3, " ", "2026-02-01", "").is_err());
        assert!(reverse_body(3, "period-2", "2026-02-30", "").is_err());
        assert!(reverse_body(3, "period-2", "01/02/2026", "").is_err());
        assert!(reverse_body(0, "period-2", "2026-02-01", "").is_err());
        assert!(reverse_body(9_007_199_254_740_991, "period-2", "2026-02-01", "").is_err());
    }

    #[test]
    fn reverse_key_uses_nonce_shape() {
        let key = reverse_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(
            key,
            reverse_key("0123456789abcdef0123456789abcdef").expect("key")
        );
        assert_ne!(
            key,
            reverse_key("fedcba9876543210fedcba9876543210").expect("key")
        );
        assert_eq!(reverse_key("short"), None);
        assert_eq!(reverse_key("0123456789abcdef0123456789abcdeg"), None);
    }

    #[test]
    fn reverse_posts_body_and_key() {
        let key = reverse_key("0123456789abcdef0123456789abcdef").expect("key");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: format!(
                    r#"{{"data":{{"reversalJournalId":"reversal-{key}","reversedJournalId":"j1"}},"context":{{}}}}"#
                ),
                seen: seen.clone(),
            },
        );
        let done =
            run(port.reverse_journal("j1", 3, "period-2", "2026-02-01", "Correction posted", &key))
                .expect("reversed");
        assert_eq!(done.reversed_journal_id, "j1");
        assert_eq!(done.reversal_journal_id, format!("reversal-{key}"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/journals/j1/reverse"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["expectedVersion"], 3);
        assert_eq!(sent["periodId"], "period-2");
        assert_eq!(sent["entryDate"], "2026-02-01");
        assert_eq!(sent["memo"], "Correction posted");
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn reverse_denied_surfaces_as_forbidden() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let key = reverse_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.reverse_journal("j1", 3, "period-2", "2026-02-01", "", &key))
            .expect_err("denied");
        assert_eq!(error, FinanceError::Forbidden("No access.".to_owned()));
    }

    #[test]
    fn reverse_rejects_bad_date_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = reverse_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.reverse_journal("j1", 3, "period-2", "2026-13-01", "", &key))
            .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn posted_parses_and_rejects_mismatch() {
        let body = r#"{"data":{"id":"j1","status":"posted","version":4},"context":{}}"#;
        let posted = posted_of(&data(body), "j1", 3).expect("posted");
        assert_eq!(posted.id, "j1");
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 4);
        assert!(posted_of(&data(body), "other", 3).is_err());
        assert!(posted_of(&data(body), "j1", 4).is_err());
        let wrong = r#"{"data":{"id":"j1","status":"draft","version":4},"context":{}}"#;
        assert!(posted_of(&data(wrong), "j1", 3).is_err());
        let stale = r#"{"data":{"id":"j1","status":"posted","version":3},"context":{}}"#;
        assert!(posted_of(&data(stale), "j1", 3).is_err());
    }

    #[test]
    fn post_body_is_strict_wire_shape() {
        assert_eq!(post_body(3).expect("body"), r#"{"expectedVersion":3}"#);
        assert!(post_body(0).is_err());
        assert!(post_body(-1).is_err());
        assert!(post_body(9_007_199_254_740_991).is_err());
    }

    #[test]
    fn post_command_key_is_server_shaped() {
        let key = post_command_key("j/1 x", 3);
        assert!(valid_command_key(&key));
        assert_eq!(key, post_command_key("j/1 x", 3));
        assert_ne!(key, post_command_key("j-1-x", 3));
        assert_ne!(key, post_command_key("j/1 x", 4));
        let prefix = "a".repeat(200);
        assert_ne!(
            post_command_key(&format!("{prefix}b"), 3),
            post_command_key(&format!("{prefix}c"), 3)
        );
    }

    #[test]
    fn post_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"j1","status":"posted","version":4},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = post_command_key("j1", 3);
        let posted = run(port.post_journal("j1", 3, &key)).expect("posted");
        assert_eq!(posted.id, "j1");
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 4);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/journals/j1/post"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":3}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn post_denied_surfaces_as_forbidden() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let error =
            run(port.post_journal("j1", 3, &post_command_key("j1", 3))).expect_err("denied");
        assert_eq!(error, FinanceError::Forbidden("No access.".to_owned()));
    }

    #[test]
    fn post_unauthenticated_surfaces_as_unauthorized() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 401,
                body: r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let error =
            run(port.post_journal("j1", 3, &post_command_key("j1", 3))).expect_err("expired");
        assert_eq!(error, FinanceError::Unauthorized);
    }

    #[test]
    fn post_rejects_stale_version_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let error =
            run(port.post_journal("j1", 0, &post_command_key("j1", 0))).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    struct QueueFake {
        replies: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
        >,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for QueueFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".into()))
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    fn err_reply(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
        })
    }

    fn get_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> (
        HttpFinancePort<QueueFake>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            QueueFake {
                replies: std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter().collect())),
                seen: seen.clone(),
            },
        );
        (port, seen)
    }

    fn invoice_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "invoice_number": format!("INV-{id}"),
            "party_name": "Acme",
            "total_minor": 500,
            "currency": "THB",
            "status": "draft",
            "version": 3,
            "kind": "receivable",
            "source_type": "standalone"
        })
    }

    fn invoice_workspace_body(row: Value) -> String {
        serde_json::json!({"data": {"invoice": row}, "context": {}}).to_string()
    }

    struct SummaryOnly;

    impl FinancePort for SummaryOnly {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
            Box::pin(async move {
                Ok(Some(Invoice {
                    id: id.to_owned(),
                    number: "INV-1".into(),
                    counterparty: "Acme".into(),
                    total_minor: 500,
                    currency: "THB".into(),
                    state: "draft".into(),
                }))
            })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn invoice_detail_default_is_unavailable_not_fabricated() {
        let port = SummaryOnly;
        assert!(run(port.get_invoice("inv1")).expect("summary").is_some());
        let error = run(port.get_invoice_detail("inv1")).expect_err("detail");
        assert_eq!(
            error,
            FinanceError::Unavailable(
                "invoice detail is not available on this connection".to_owned()
            )
        );
    }

    #[test]
    fn invoice_detail_derives_version_kind_and_source_from_row() {
        let (port, seen) = get_port(vec![reply(&invoice_workspace_body(invoice_row("inv1")))]);
        let detail = run(port.get_invoice_detail("inv1"))
            .expect("detail")
            .expect("found");
        assert_eq!(detail.invoice.id, "inv1");
        assert_eq!(detail.version, 3);
        assert_eq!(detail.kind, "receivable");
        assert_eq!(detail.source_type, "standalone");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/invoices/inv1/workspace"));
    }

    #[test]
    fn invoice_summary_uses_by_id_detail() {
        let (port, seen) = get_port(vec![reply(&invoice_workspace_body(invoice_row("inv1")))]);
        let invoice = run(port.get_invoice("inv1"))
            .expect("summary")
            .expect("found");
        assert_eq!(invoice.id, "inv1");
        assert_eq!(invoice.number, "INV-inv1");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/invoices/inv1/workspace"));
    }

    #[test]
    fn invoice_detail_not_found_code_is_none() {
        let (port, seen) = get_port(vec![err_reply(
            404,
            "INVOICE_NOT_FOUND",
            "Invoice not found in this company.",
        )]);
        let detail = run(port.get_invoice_detail("inv1")).expect("read");
        assert_eq!(detail, None);
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn invoice_detail_transport_error_is_unavailable() {
        let (port, _seen) = get_port(vec![Err("connection refused".into())]);
        let error = run(port.get_invoice_detail("inv1")).expect_err("transport");
        assert_eq!(
            error,
            FinanceError::Unavailable("connection refused".to_owned())
        );
    }

    #[test]
    fn invoice_detail_forbidden_surfaces_as_forbidden() {
        let (port, _seen) = get_port(vec![err_reply(403, "FORBIDDEN", "No access.")]);
        let error = run(port.get_invoice_detail("inv1")).expect_err("denied");
        assert_eq!(error, FinanceError::Forbidden("No access.".to_owned()));
    }

    #[test]
    fn invoice_detail_generic_404_is_error_not_missing_invoice() {
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        let error = run(port.get_invoice_detail("inv1")).expect_err("generic 404");
        assert_eq!(error, FinanceError::NotFound);
    }

    #[test]
    fn invoice_detail_malformed_row_is_unavailable() {
        let mut row = invoice_row("inv1");
        row.as_object_mut().expect("object").remove("version");
        let (port, _seen) = get_port(vec![reply(&invoice_workspace_body(row))]);
        let error = run(port.get_invoice_detail("inv1")).expect_err("malformed");
        assert_eq!(
            error,
            FinanceError::Unavailable("malformed invoice row".to_owned())
        );
    }

    #[test]
    fn invoice_detail_id_mismatch_is_unavailable() {
        let (port, seen) = get_port(vec![reply(&invoice_workspace_body(invoice_row("other")))]);
        let error = run(port.get_invoice_detail("inv1")).expect_err("mismatch");
        assert_eq!(
            error,
            FinanceError::Unavailable("malformed invoice row".to_owned())
        );
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn invoice_detail_empty_id_is_invalid_without_transport() {
        let (port, seen) = get_port(vec![]);
        let error = run(port.get_invoice_detail("")).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn privileged_then_context_less_get_keeps_seen_access() {
        let privileged =
            r#"{"data":[],"context":{"permissions":["finance.read","finance.write"]}}"#;
        let plain = r#"{"data":[],"context":{}}"#;
        let (port, _seen) = get_port(vec![
            reply(privileged),
            reply(plain),
            reply(privileged),
            reply(plain),
        ]);
        let due = run(port.list_due_drafts()).expect("due");
        assert!(due.access.can_write());
        let due = run(port.list_due_drafts()).expect("due");
        assert_eq!(due.access, Access::none());
        assert_eq!(
            run(port.access()).expect("access"),
            Access {
                read: true,
                write: true,
                approve: false,
                pay: false,
                role: None,
            }
        );
        let adjustments = run(port.list_book_adjustments()).expect("adjustments");
        assert!(adjustments.access.can_write());
        let adjustments = run(port.list_book_adjustments()).expect("adjustments");
        assert_eq!(adjustments.access, Access::none());
        assert!(
            run(port.access())
                .expect("access")
                .can_write()
        );
        let port = port.with_context(
            erpx_client::Context::new("co-1", "asg-1", 1, 1, None, None).expect("context"),
        );
        assert_eq!(run(port.access()).expect("access"), Access::none());
    }

    #[test]
    fn conflict_409_is_definite_not_unavailable() {
        let (port, _seen) = get_port(vec![err_reply(
            409,
            "VERSION_CONFLICT",
            "The record changed. Refresh it.",
        )]);
        let error = run(port.list_invoices(None)).expect_err("conflict");
        assert_eq!(
            error,
            FinanceError::Conflict("The record changed. Refresh it.".to_owned())
        );
        assert!(!matches!(error, FinanceError::Unavailable(_)));
    }

    #[test]
    fn amounts_over_max_minor_are_malformed() {
        let mut row = invoice_row("inv1");
        row["total_minor"] = serde_json::json!(9_007_199_254_740_992i64);
        assert!(invoice_detail_of(&row, "inv1").is_err());
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","debit_minor":9007199254740992,"credit_minor":0}]},"context":{}}"#;
        assert!(journal_detail_of(&data(body), "j1").is_err());
    }

    fn refund_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "direction": "outgoing",
            "currency": "THB",
            "amount_minor": 12500,
            "outstanding_minor": 12500,
            "status": "pending",
            "version": 2,
            "return_number": "RET-1",
            "party_name": "Acme",
            "beneficiary_name": null,
            "beneficiary_account": null
        })
    }

    fn refund_workspace_body(owner: Value) -> String {
        serde_json::json!({
            "data": {
                "owner": owner,
                "instructions": [{
                    "id": "ins1",
                    "amount_minor": 5000,
                    "planned_date": "2026-02-01",
                    "bank_account": "bank-1",
                    "status": "prepared",
                    "version": 1
                }],
                "accounts": [],
                "periods": [],
                "bank": [],
                "fxAccounts": [],
                "canApprove": true,
                "canPay": false,
                "canReviewException": true,
                "userId": "user-9"
            },
            "context": {"role": "accountant", "permissions": ["finance.read", "finance.write", "finance.approve"]}
        })
        .to_string()
    }

    #[test]
    fn refund_row_parses_strictly() {
        let row = refund_of(&refund_row("rf1")).expect("refund");
        assert_eq!(row.number, "RET-1");
        assert_eq!(row.counterparty, "Acme");
        assert_eq!(row.amount_minor, 12500);
        assert_eq!(row.outstanding_minor, 12500);
        assert_eq!(row.version, 2);
        assert_eq!(row.beneficiary_name, None);
        let mut no_number = refund_row("rf1");
        no_number
            .as_object_mut()
            .expect("object")
            .insert("return_number".to_owned(), Value::Null);
        assert_eq!(refund_of(&no_number).expect("refund").number, "");
        let mut zero_amount = refund_row("rf1");
        zero_amount["amount_minor"] = serde_json::json!(0);
        assert!(refund_of(&zero_amount).is_none());
        let mut over_outstanding = refund_row("rf1");
        over_outstanding["outstanding_minor"] = serde_json::json!(12501);
        assert!(refund_of(&over_outstanding).is_none());
        let mut no_version = refund_row("rf1");
        no_version
            .as_object_mut()
            .expect("object")
            .remove("version");
        assert!(refund_of(&no_version).is_none());
        let mut sideways = refund_row("rf1");
        sideways["direction"] = serde_json::json!("sideways");
        assert!(refund_of(&sideways).is_none());
        let mut numeric_number = refund_row("rf1");
        numeric_number["return_number"] = serde_json::json!(7);
        assert!(refund_of(&numeric_number).is_none());
    }

    #[test]
    fn refund_list_and_detail_read_real_shapes() {
        let list_body = serde_json::json!({
            "data": [refund_row("rf1"), refund_row("rf2")],
            "context": {"role": "viewer", "permissions": ["finance.read"]}
        })
        .to_string();
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: list_body,
            },
        );
        let page = run(port.list_refunds()).expect("refund page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].id, "rf2");
        assert!(page.access.read && !page.access.can_write());
        let (port, seen) = get_port(vec![reply(&refund_workspace_body(refund_row("rf1")))]);
        let detail = run(port.get_refund_detail("rf1"))
            .expect("refund detail")
            .expect("some refund");
        assert_eq!(detail.refund.counterparty, "Acme");
        assert_eq!(detail.instructions.len(), 1);
        assert_eq!(detail.instructions[0].planned_date, "2026-02-01");
        assert!(detail.can_approve && !detail.can_pay && detail.can_review_exception);
        assert!(detail.access.can_approve());
        assert_eq!(detail.access.role.as_deref(), Some("accountant"));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn refund_detail_not_found_and_malformed_states() {
        let (port, _seen) = get_port(vec![err_reply(
            404,
            "REFUND_NOT_FOUND",
            "Refund obligation not found.",
        )]);
        assert_eq!(run(port.get_refund_detail("gone")).expect("missing"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert_eq!(
            run(port.get_refund_detail("rf1")).expect_err("generic 404"),
            FinanceError::NotFound
        );
        let mut bad_flags = refund_workspace_body(refund_row("rf1"));
        bad_flags = bad_flags.replace("\"canApprove\":true", "\"canApprove\":\"yes\"");
        let (port, _seen) = get_port(vec![reply(&bad_flags)]);
        assert!(matches!(
            run(port.get_refund_detail("rf1")).expect_err("bad flag"),
            FinanceError::Unavailable(_)
        ));
        let (port, _seen) = get_port(vec![reply(&refund_workspace_body(refund_row("other")))]);
        assert!(matches!(
            run(port.get_refund_detail("rf1")).expect_err("mismatch"),
            FinanceError::Unavailable(_)
        ));
        let (port, seen) = get_port(vec![]);
        assert!(matches!(
            run(port.get_refund_detail("")).expect_err("empty id"),
            FinanceError::Invalid(_)
        ));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn approved_parses_and_rejects_mismatch() {
        let body = r#"{"id":"rf1","status":"approved","version":3}"#;
        let parsed: Value = serde_json::from_str(body).expect("json");
        let done = approved_of(&parsed, "rf1", 2).expect("approved");
        assert_eq!(done.version, 3);
        assert!(approved_of(&parsed, "rf1", 3).is_err());
        assert!(approved_of(&parsed, "other", 2).is_err());
        let pending = r#"{"id":"rf1","status":"pending","version":3}"#;
        let parsed: Value = serde_json::from_str(pending).expect("json");
        assert!(approved_of(&parsed, "rf1", 2).is_err());
    }

    #[test]
    fn approve_body_and_validation_mirror_server() {
        let body = approve_body(2, "  Verified return  ", " Acme Co ", " 123-456 ").expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 2,
                "reason": "Verified return",
                "beneficiaryName": "Acme Co",
                "beneficiaryAccount": "123-456"
            })
        );
        assert!(validate_approve(0, "Verified return", "Acme Co", "123-456").is_err());
        assert!(validate_approve(2, "ab", "Acme Co", "123-456").is_err());
        assert!(validate_approve(2, "Verified return", "A", "123-456").is_err());
        assert!(validate_approve(2, "Verified return", "Acme Co", "12").is_err());
        assert!(validate_approve(2, &"x".repeat(1001), "Acme Co", "123-456").is_err());
        assert!(validate_approve(2, "Verified return", &"y".repeat(161), "123-456").is_err());
        assert!(validate_approve(2, "\u{1f600}", "Acme Co", "123-456").is_err());
        assert!(validate_approve(2, "\u{1f600}\u{1f600}", "Acme Co", "123-456").is_ok());
    }

    #[test]
    fn approve_key_uses_nonce_shape() {
        let key = approve_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(
            key,
            approve_key("0123456789abcdef0123456789abcdef").expect("key")
        );
        assert_ne!(
            key,
            approve_key("fedcba9876543210fedcba9876543210").expect("key")
        );
        assert_eq!(approve_key("short"), None);
        assert_eq!(approve_key("0123456789abcdef0123456789abcdeg"), None);
    }

    #[test]
    fn approve_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"rf1","status":"approved","version":3},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = approve_key("0123456789abcdef0123456789abcdef").expect("key");
        let done =
            run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
                .expect("approved");
        assert_eq!(done.status, "approved");
        assert_eq!(done.version, 3);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/refunds/rf1/approve"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["beneficiaryName"], "Acme Co");
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn approve_rejects_bad_input_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = approve_key("0123456789abcdef0123456789abcdef").expect("key");
        let error =
            run(port.approve_refund("rf1", 0, "Verified return", "Acme Co", "123-456", &key))
                .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error =
            run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", "bad"))
                .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn approve_denied_surfaces_as_forbidden() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"INDEPENDENT_APPROVER_REQUIRED","message":"The refund requires independent review."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let key = approve_key("0123456789abcdef0123456789abcdef").expect("key");
        let error =
            run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
                .expect_err("denied");
        assert_eq!(
            error,
            FinanceError::Forbidden("The refund requires independent review.".to_owned())
        );
    }

    fn refund_instruction_input() -> RefundInstructionInput {
        RefundInstructionInput {
            expected_version: 2,
            amount: "100.00".to_owned(),
            planned_date: "2026-01-15".to_owned(),
            cash_account_id: "cash-1".to_owned(),
            fx_gain_account_id: None,
            fx_loss_account_id: None,
        }
    }

    #[test]
    fn refund_instruction_body_and_validation_mirror_server() {
        let body = refund_instruction_body(&refund_instruction_input()).expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 2,
                "amount": "100.00",
                "plannedDate": "2026-01-15",
                "bankAccount": "cash-1",
                "cashAccountId": "cash-1"
            })
        );
        let mut with_fx = refund_instruction_input();
        with_fx.fx_gain_account_id = Some("fx-gain-1".to_owned());
        with_fx.fx_loss_account_id = Some("fx-loss-1".to_owned());
        let body = refund_instruction_body(&with_fx).expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(sent["fxGainAccountId"], "fx-gain-1");
        assert_eq!(sent["fxLossAccountId"], "fx-loss-1");
        let mut bad = refund_instruction_input();
        bad.expected_version = 0;
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.amount = "10.005".to_owned();
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.amount = "-100.00".to_owned();
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.amount = "0.00".to_owned();
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.planned_date = "2026-13-01".to_owned();
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.cash_account_id = String::new();
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.cash_account_id = "c".repeat(161);
        assert!(validate_refund_instruction(&bad).is_err());
        let mut bad = refund_instruction_input();
        bad.fx_gain_account_id = Some(" ".to_owned());
        assert!(validate_refund_instruction(&bad).is_err());
    }

    #[test]
    fn refund_instruction_key_uses_nonce_shape() {
        let key = refund_instruction_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(
            key,
            refund_instruction_key("0123456789abcdef0123456789abcdef").expect("key")
        );
        assert_ne!(
            key,
            refund_instruction_key("fedcba9876543210fedcba9876543210").expect("key")
        );
        assert_eq!(refund_instruction_key("short"), None);
        let approve = approve_key("0123456789abcdef0123456789abcdef").expect("key");
        assert_ne!(key, approve);
    }

    #[test]
    fn refund_export_body_and_validation_mirror_server() {
        let items = vec![RefundExportItem {
            id: " ins-1 ".to_owned(),
            expected_version: 1,
        }];
        let sent: Value =
            serde_json::from_str(&refund_export_body(&items).expect("body")).expect("json");
        assert_eq!(sent["instructions"][0]["id"], "ins-1");
        assert_eq!(sent["instructions"][0]["expectedVersion"], 1);
        assert!(validate_refund_export(&[]).is_err());
        let many: Vec<RefundExportItem> = (0..101)
            .map(|index| RefundExportItem {
                id: format!("ins-{index}"),
                expected_version: 1,
            })
            .collect();
        assert!(validate_refund_export(&many).is_err());
        assert!(validate_refund_export(&[RefundExportItem {
            id: " ".to_owned(),
            expected_version: 1,
        }])
        .is_err());
        assert!(validate_refund_export(&[RefundExportItem {
            id: "ins-1".to_owned(),
            expected_version: 0,
        }])
        .is_err());
        let key = refund_export_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(refund_export_key("short"), None);
    }

    #[test]
    fn refund_confirm_body_and_validation_mirror_server() {
        let sent: Value = serde_json::from_str(
            &refund_confirm_body(2, " bt-1 ", 3, " period-1 ", " REF-1 ", " Bank matched. ")
                .expect("body"),
        )
        .expect("json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["bankTransactionId"], "bt-1");
        assert_eq!(sent["bankVersion"], 3);
        assert_eq!(sent["periodId"], "period-1");
        assert_eq!(sent["bankReference"], "REF-1");
        assert_eq!(sent["evidence"], "Bank matched.");
        assert!(validate_refund_confirm(0, "bt-1", 3, "period-1", "REF-1", "Bank matched.").is_err());
        assert!(validate_refund_confirm(2, " ", 3, "period-1", "REF-1", "Bank matched.").is_err());
        assert!(validate_refund_confirm(2, "bt-1", 0, "period-1", "REF-1", "Bank matched.").is_err());
        assert!(validate_refund_confirm(2, "bt-1", 3, " ", "REF-1", "Bank matched.").is_err());
        assert!(validate_refund_confirm(2, "bt-1", 3, "period-1", "R", "Bank matched.").is_err());
        assert!(validate_refund_confirm(2, "bt-1", 3, "period-1", "REF-1", "No").is_err());
        let key = refund_confirm_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_ne!(key, refund_export_key("0123456789abcdef0123456789abcdef").expect("key"));
        assert_eq!(refund_confirm_key("short"), None);
    }

    #[test]
    fn refund_exception_body_and_validation_mirror_server() {
        let sent: Value =
            serde_json::from_str(&refund_exception_body(2, " unknown ", " Bank unsure. ").expect("body"))
                .expect("json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["outcome"], "unknown");
        assert_eq!(sent["evidence"], "Bank unsure.");
        assert!(validate_refund_exception(0, "unknown", "Bank unsure.").is_err());
        assert!(validate_refund_exception(2, "bogus", "Bank unsure.").is_err());
        assert!(validate_refund_exception(2, "failed", "No").is_err());
        let key = refund_exception_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(refund_exception_key("short"), None);
    }

    #[test]
    fn refund_export_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sha = "a".repeat(64);
        let body = format!(
            r#"{{"data":{{"id":"exp-1","format":"csv","content":"id,amount\nins-1,-100.00","sha256":"{sha}","rows":1,"confirmationRequired":true}},"context":{{}}}}"#
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body,
                seen: seen.clone(),
            },
        );
        let key = refund_export_key("0123456789abcdef0123456789abcdef").expect("key");
        let items = [RefundExportItem {
            id: "ins-1".to_owned(),
            expected_version: 1,
        }];
        let done = run(port.export_refund_instructions(&items, &key)).expect("exported");
        assert_eq!(done.format, "csv");
        assert_eq!(done.rows, 1);
        assert!(done.confirmation_required);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/refund-instructions/export"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["instructions"][0]["id"], "ins-1");
        assert_eq!(sent["instructions"][0]["expectedVersion"], 1);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn refund_export_rejects_bad_input_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = refund_export_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.export_refund_instructions(&[], &key)).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let items = [RefundExportItem {
            id: "ins-1".to_owned(),
            expected_version: 1,
        }];
        let error = run(port.export_refund_instructions(&items, "bad")).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn refund_confirm_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"ins-1","status":"confirmed","version":3,"paymentId":"pay-1","journalId":"j-1","fxJournalId":null,"baseCarryingMinor":10000,"cashBaseMinor":10000,"realizedFxMinor":0,"bankTransactionId":"bt-1"},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = refund_confirm_key("0123456789abcdef0123456789abcdef").expect("key");
        let done = run(port.confirm_refund_instruction(
            "ins-1",
            2,
            "bt-1",
            3,
            "period-1",
            "REF-1",
            "Bank matched.",
            &key,
        ))
        .expect("confirmed");
        assert_eq!(done.status, "confirmed");
        assert_eq!(done.version, 3);
        assert_eq!(done.payment_id, "pay-1");
        assert_eq!(done.fx_journal_id, None);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/refund-instructions/ins-1/confirm"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["bankTransactionId"], "bt-1");
        assert_eq!(sent["bankVersion"], 3);
        assert_eq!(sent["periodId"], "period-1");
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn refund_confirm_rejects_bad_input_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = refund_confirm_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.confirm_refund_instruction(
            "ins-1",
            2,
            "bt-1",
            0,
            "period-1",
            "REF-1",
            "Bank matched.",
            &key,
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(port.confirm_refund_instruction(
            "ins-1",
            2,
            "bt-1",
            3,
            "period-1",
            "REF-1",
            "No",
            &key,
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(port.confirm_refund_instruction(
            "ins-1",
            2,
            "bt-1",
            3,
            "period-1",
            "REF-1",
            "Bank matched.",
            "bad",
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn refund_exception_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"ins-1","status":"unknown","version":3},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = refund_exception_key("0123456789abcdef0123456789abcdef").expect("key");
        let done = run(port.record_refund_exception(
            "ins-1",
            2,
            "unknown",
            "Bank outcome unknown.",
            &key,
        ))
        .expect("excepted");
        assert_eq!(done.status, "unknown");
        assert_eq!(done.version, 3);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/refund-instructions/ins-1/exception"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["outcome"], "unknown");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn refund_exception_rejects_bad_input_before_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = refund_exception_key("0123456789abcdef0123456789abcdef").expect("key");
        let error = run(port.record_refund_exception(
            "ins-1",
            2,
            "bogus",
            "Bank outcome unknown.",
            &key,
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(port.record_refund_exception(
            "ins-1",
            2,
            "unknown",
            "Bank outcome unknown.",
            "bad",
        ))
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn refund_confirm_context_parses_bank_and_periods() {
        let mut owner = refund_row("rf1");
        owner["status"] = serde_json::json!("approved");
        let body = serde_json::json!({
            "data": {
                "owner": owner,
                "instructions": [],
                "accounts": [],
                "periods": [{
                    "id": "period-1",
                    "name": "Jan 2026",
                    "start_date": "2026-01-01",
                    "end_date": "2026-01-31"
                }],
                "bank": [{
                    "id": "bt-1",
                    "external_id": "EXT-1",
                    "description": "Refund payout",
                    "transaction_date": "2026-01-16",
                    "amount_minor": -12500,
                    "currency": "THB",
                    "match_status": "unmatched",
                    "matched_type": null,
                    "matched_id": null,
                    "version": 3,
                    "bank_account": "bank-1",
                    "statement_number": "S-1"
                }],
                "fxAccounts": [],
                "canApprove": false,
                "canPay": true,
                "canReviewException": false
            },
            "context": {"role": "treasurer", "permissions": ["finance.read", "finance.pay"]}
        })
        .to_string();
        let (port, _seen) = get_port(vec![reply(&body)]);
        let context = run(port.get_refund_confirm_context("rf1"))
            .expect("context")
            .expect("some refund");
        assert_eq!(context.refund_id, "rf1");
        assert_eq!(context.bank.len(), 1);
        assert_eq!(context.bank[0].id, "bt-1");
        assert_eq!(context.bank[0].amount_minor, -12_500);
        assert_eq!(context.bank[0].bank_account, "bank-1");
        assert_eq!(context.bank[0].version, 3);
        assert_eq!(context.periods.len(), 1);
        assert_eq!(context.periods[0].name, "Jan 2026");
        assert!(context.access.read && context.access.pay);
    }

    #[test]
    fn refund_prepare_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"refund-instruction-1","obligationId":"rf1","status":"prepared","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = refund_instruction_key("0123456789abcdef0123456789abcdef").expect("key");
        let done = run(
            port.prepare_refund_instruction("rf1", &refund_instruction_input(), &key),
        )
        .expect("prepared");
        assert_eq!(done.id, "refund-instruction-1");
        assert_eq!(done.obligation_id, "rf1");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/refunds/rf1/instructions"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["bankAccount"], "cash-1");
        assert_eq!(sent["cashAccountId"], "cash-1");
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn refund_prepare_rejections_stay_local_and_denied() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: String::new(),
                seen: seen.clone(),
            },
        );
        let key = refund_instruction_key("0123456789abcdef0123456789abcdef").expect("key");
        let mut bad = refund_instruction_input();
        bad.amount = "0.00".to_owned();
        let error = run(port.prepare_refund_instruction("rf1", &bad, &key)).expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(
            port.prepare_refund_instruction("rf1", &refund_instruction_input(), "bad"),
        )
        .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        assert!(seen.lock().expect("lock").is_empty());
        let denied = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"INDEPENDENT_PAYER_REQUIRED","message":"A different treasury officer must execute the approved obligation."},"context":{}}"#
                    .to_owned(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        let error = run(
            denied.prepare_refund_instruction("rf1", &refund_instruction_input(), &key),
        )
        .expect_err("denied");
        assert_eq!(
            error,
            FinanceError::Forbidden(
                "A different treasury officer must execute the approved obligation.".to_owned()
            )
        );
        let mismatched = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"refund-instruction-1","obligationId":"other","status":"prepared","version":1},"context":{}}"#
                    .to_owned(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        let error = run(
            mismatched.prepare_refund_instruction("rf1", &refund_instruction_input(), &key),
        )
        .expect_err("mismatched");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    fn refund_payout_workspace_body() -> String {
        r#"{"data":{"owner":{"id":"rf1","version":2,"amount_minor":25000,"outstanding_minor":25000,"direction":"outgoing","party_name":"Acme Co","currency":"THB","status":"approved","return_number":"RT-1","beneficiary_name":"Niran","beneficiary_account":"123-4","return_date":"2026-01-10"},"instructions":[],"accounts":[{"id":"cash-1","code":"1010","name":"Cash THB"}],"fxAccounts":[{"id":"fx-gain-1","code":"8010","name":"FX gain","category":"other_income"},{"id":"fx-loss-1","code":"8020","name":"FX loss","category":"other_expense"}],"canApprove":false,"canPay":true,"canReviewException":false},"context":{"role":"treasurer","permissions":["finance.read","finance.pay"]}}"#
            .to_owned()
    }

    #[test]
    fn refund_payout_context_parses_workspace() {
        let body = refund_payout_workspace_body();
        let parsed = data(&body);
        let context = refund_payout_context_of(&parsed, "rf1").expect("context");
        assert_eq!(context.status, "approved");
        assert_eq!(context.version, 2);
        assert_eq!(context.outstanding_minor, 25_000);
        assert_eq!(context.return_date.as_deref(), Some("2026-01-10"));
        assert!(context.can_pay);
        assert_eq!(context.accounts.len(), 1);
        assert_eq!(context.accounts[0].id, "cash-1");
        assert_eq!(context.accounts[0].category, None);
        assert_eq!(context.fx_accounts.len(), 2);
        assert_eq!(context.fx_accounts[0].category.as_deref(), Some("other_income"));
        assert!(refund_payout_context_of(&parsed, "other").is_err());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            YearGetFake {
                status: 200,
                body,
                seen: seen.clone(),
            },
        );
        let fetched = run(port.get_refund_payout_context("rf1"))
            .expect("fetched")
            .expect("found");
        assert!(fetched.access.read && fetched.access.pay);
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/refunds/rf1"));
        let missing = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            YearGetFake {
                status: 404,
                body: r#"{"error":{"code":"REFUND_NOT_FOUND","message":"Refund obligation not found."},"context":{}}"#
                    .to_owned(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        assert_eq!(run(missing.get_refund_payout_context("rf1")).expect("missing"), None);
    }

    fn book_rule_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "company_id": "co1",
            "primary_chart_id": "chart-1",
            "secondary_chart_id": "chart-2",
            "primary_name": "Main",
            "secondary_name": "Second",
            "effective_date": "2026-01-01",
            "status": "approved",
            "version": 2,
            "prepared_by": "user-1",
            "reviewed_by": "user-2",
            "reason": "Statutory ledger",
            "opening_hash": "hash-1"
        })
    }

    fn book_workspace_data() -> Value {
        serde_json::json!({
            "definitions": [{
                "id": "dim-1",
                "company_id": "co1",
                "code": "region",
                "name": "Region",
                "required": 1,
                "status": "active",
                "version": 1
            }],
            "values": [{
                "id": "val-1",
                "dimension_id": "dim-1",
                "company_id": "co1",
                "code": "north",
                "name": "North",
                "status": "active",
                "version": 1
            }],
            "rules": [book_rule_row("rule-1")],
            "mappings": [{
                "rule_id": "rule-1",
                "primary_account_id": "acct-1",
                "secondary_account_id": "acct-2"
            }],
            "charts": [
                {"id": "chart-1", "name": "Main", "base_currency": "THB"},
                {"id": "chart-2", "name": "Second", "base_currency": "THB"}
            ],
            "accounts": [
                {"id": "acct-1", "chart_id": "chart-1", "code": "1000", "name": "Cash"},
                {"id": "acct-2", "chart_id": "chart-2", "code": "1000", "name": "Cash"}
            ],
            "periods": [{
                "id": "per-1",
                "name": "2026-01",
                "start_date": "2026-01-01",
                "end_date": "2026-01-31"
            }]
        })
    }

    fn book_workspace_body() -> String {
        serde_json::json!({
            "data": book_workspace_data(),
            "context": {"role": "accountant", "permissions": ["finance.read", "finance.write"]}
        })
        .to_string()
    }

    #[test]
    fn book_rule_parses_strictly() {
        let rule = book_rule_of(&book_rule_row("rule-1")).expect("rule");
        assert_eq!(rule.primary_name, "Main");
        assert_eq!(rule.secondary_name, "Second");
        assert_eq!(rule.effective_date, "2026-01-01");
        assert_eq!(rule.status, "approved");
        assert_eq!(rule.version, 2);
        let mut same_chart = book_rule_row("rule-1");
        same_chart["secondary_chart_id"] = serde_json::json!("chart-1");
        assert!(book_rule_of(&same_chart).is_none());
        let mut bad_status = book_rule_row("rule-1");
        bad_status["status"] = serde_json::json!("posted");
        assert!(book_rule_of(&bad_status).is_none());
        let mut bad_date = book_rule_row("rule-1");
        bad_date["effective_date"] = serde_json::json!("2026-02-30");
        assert!(book_rule_of(&bad_date).is_none());
        let mut zero_version = book_rule_row("rule-1");
        zero_version["version"] = serde_json::json!(0);
        assert!(book_rule_of(&zero_version).is_none());
        let mut numeric_name = book_rule_row("rule-1");
        numeric_name["primary_name"] = serde_json::json!(7);
        assert!(book_rule_of(&numeric_name).is_none());
    }

    #[test]
    fn book_workspace_reads_real_shape() {
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: book_workspace_body(),
            },
        );
        let workspace = run(port.get_book_workspace()).expect("book workspace");
        assert_eq!(workspace.rules.len(), 1);
        assert_eq!(workspace.rules[0].secondary_name, "Second");
        assert_eq!(workspace.mappings.len(), 1);
        assert_eq!(workspace.mappings[0].secondary_account_id, "acct-2");
        assert_eq!(workspace.definitions.len(), 1);
        assert!(workspace.definitions[0].required);
        assert_eq!(workspace.values[0].code, "north");
        assert_eq!(workspace.charts.len(), 2);
        assert_eq!(workspace.accounts[1].chart_id, "chart-2");
        assert_eq!(workspace.periods.len(), 1);
        assert_eq!(workspace.periods[0].end_date, "2026-01-31");
        assert!(workspace.access.read && workspace.access.can_write());
        assert_eq!(workspace.access.role.as_deref(), Some("accountant"));
    }

    #[test]
    fn book_workspace_rejects_malformed_sections() {
        let missing = book_workspace_of(&serde_json::json!({"definitions": []}), Access::none())
            .expect_err("missing sections must fail");
        assert!(matches!(missing, FinanceError::Unavailable(_)));
        let mut orphan_mapping = book_workspace_data();
        orphan_mapping["mappings"][0]["rule_id"] = serde_json::json!("gone");
        assert!(matches!(
            book_workspace_of(&orphan_mapping, Access::none()).expect_err("orphan mapping"),
            FinanceError::Unavailable(_)
        ));
        let mut orphan_value = book_workspace_data();
        orphan_value["values"][0]["dimension_id"] = serde_json::json!("gone");
        assert!(matches!(
            book_workspace_of(&orphan_value, Access::none()).expect_err("orphan value"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_required = book_workspace_data();
        bad_required["definitions"][0]["required"] = serde_json::json!(2);
        assert!(matches!(
            book_workspace_of(&bad_required, Access::none()).expect_err("bad required"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_currency = book_workspace_data();
        bad_currency["charts"][0]["base_currency"] = serde_json::json!("TH");
        assert!(matches!(
            book_workspace_of(&bad_currency, Access::none()).expect_err("bad currency"),
            FinanceError::Unavailable(_)
        ));
        let mut reversed_period = book_workspace_data();
        reversed_period["periods"][0]["end_date"] = serde_json::json!("2025-12-31");
        assert!(matches!(
            book_workspace_of(&reversed_period, Access::none()).expect_err("reversed period"),
            FinanceError::Unavailable(_)
        ));
        let mut same_account = book_workspace_data();
        same_account["mappings"][0]["secondary_account_id"] = serde_json::json!("acct-1");
        assert!(matches!(
            book_workspace_of(&same_account, Access::none()).expect_err("same account"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn book_workspace_denied_and_unauthorized() {
        let (port, _seen) = get_port(vec![err_reply(
            403,
            "PACKAGE_REQUIRED",
            "An accounting product is required.",
        )]);
        assert_eq!(
            run(port.get_book_workspace()).expect_err("denied"),
            FinanceError::Forbidden("An accounting product is required.".to_owned())
        );
        let (port, _seen) = get_port(vec![err_reply(401, "UNAUTHORIZED", "Sign in required.")]);
        assert_eq!(
            run(port.get_book_workspace()).expect_err("unauthenticated"),
            FinanceError::Unauthorized
        );
        let (port, seen) = get_port(vec![err_reply(500, "INTERNAL", "Boom.")]);
        assert!(matches!(
            run(port.get_book_workspace()).expect_err("server failure"),
            FinanceError::Unavailable(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn book_workspace_default_is_unavailable_not_fabricated() {
        let error = run(SummaryOnly.get_book_workspace()).expect_err("default must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    fn accrual_input() -> AccrualScheduleInput {
        AccrualScheduleInput {
            description: "Monthly rent accrual".to_owned(),
            debit_account_id: "acct-debit".to_owned(),
            credit_account_id: "acct-credit".to_owned(),
            currency: "thb".to_owned(),
            total: "1200.50".to_owned(),
            start_date: "2025-01-01".to_owned(),
            end_date: "2025-12-01".to_owned(),
            frequency: "monthly".to_owned(),
        }
    }

    fn accrual_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "schedules": [{
                    "id": "sched-1",
                    "description": "Monthly rent accrual",
                    "debit_account_id": "acct-debit",
                    "credit_account_id": "acct-credit",
                    "debit_code": "6100",
                    "debit_name": "Rent expense",
                    "credit_code": "2100",
                    "credit_name": "Accrued liabilities",
                    "currency": "THB",
                    "total_minor": 120050,
                    "start_date": "2025-01-01",
                    "end_date": "2025-12-01",
                    "next_run_date": "2025-01-01",
                    "frequency": "monthly",
                    "status": "draft",
                    "version": 1,
                    "created_by": "user-1"
                }],
                "runs": [{
                    "id": "run-1",
                    "schedule_id": "sched-1",
                    "description": "Monthly rent accrual",
                    "period_start": "2025-01-01",
                    "period_end": "2025-01-31",
                    "amount_minor": 10004,
                    "currency": "THB",
                    "journal_id": "journal-1",
                    "schedule_version": 1,
                    "status": "prepared",
                    "version": 1,
                    "prepared_by": "user-2"
                }],
                "accounts": [
                    {"id": "acct-debit", "code": "6100", "name": "Rent expense", "currency": "THB"},
                    {"id": "acct-credit", "code": "2100", "name": "Accrued liabilities", "currency": "THB"}
                ]
            },
            "context": {"role": "accountant", "userId": "user-9", "permissions": ["finance.read", "finance.write"]}
        })
        .to_string()
    }

    #[test]
    fn accrual_workspace_parses_rows_and_rejects_malformed() {
        let body = accrual_workspace_body();
        let workspace = accrual_workspace_of(
            &data(&body),
            access_of_body(&body).expect("access"),
            context_user_id(&body),
        )
        .expect("workspace");
        assert_eq!(workspace.schedules.len(), 1);
        assert_eq!(workspace.schedules[0].total_minor, 120_050);
        assert_eq!(workspace.schedules[0].debit_code, "6100");
        assert_eq!(workspace.runs[0].amount_minor, 10_004);
        assert_eq!(workspace.accounts.len(), 2);
        assert!(workspace.access.read && workspace.access.write && !workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("user-9"));
        let mut bad = data(&body);
        bad["schedules"][0]["status"] = serde_json::json!("bogus");
        assert!(matches!(
            accrual_workspace_of(&bad, Access::none(), None).expect_err("bad status"),
            FinanceError::Unavailable(_)
        ));
        let mut missing = data(&body);
        missing.as_object_mut().expect("object").remove("runs");
        assert!(matches!(
            accrual_workspace_of(&missing, Access::none(), None).expect_err("missing runs"),
            FinanceError::Unavailable(_)
        ));
        let mut empty_creator = data(&body);
        empty_creator["schedules"][0]["created_by"] = serde_json::json!("");
        assert!(accrual_workspace_of(&empty_creator, Access::none(), None).is_err());
        let mut empty_preparer = data(&body);
        empty_preparer["runs"][0]["prepared_by"] = serde_json::json!("");
        assert!(accrual_workspace_of(&empty_preparer, Access::none(), None).is_err());
        let mut numeric_code = data(&body);
        numeric_code["schedules"][0]["debit_code"] = serde_json::json!(6100);
        assert!(accrual_workspace_of(&numeric_code, Access::none(), None).is_err());
    }

    #[test]
    fn accrual_create_body_and_validation() {
        let input = accrual_input();
        let body: Value =
            serde_json::from_str(&accrual_create_body(&input).expect("body")).expect("json");
        assert_eq!(body["description"], "Monthly rent accrual");
        assert_eq!(body["debitAccountId"], "acct-debit");
        assert_eq!(body["currency"], "THB");
        assert_eq!(body["total"], "1200.50");
        assert_eq!(body["frequency"], "monthly");
        let mut same = accrual_input();
        same.credit_account_id = same.debit_account_id.clone();
        assert_eq!(
            validate_accrual_create(&same).expect_err("same account"),
            "Debit and credit accounts must be different."
        );
        let mut reversed = accrual_input();
        reversed.end_date = "2024-12-01".to_owned();
        assert_eq!(
            validate_accrual_create(&reversed).expect_err("reversed dates"),
            "Accrual end date must follow the start date."
        );
        let mut zero = accrual_input();
        zero.total = "0".to_owned();
        assert!(validate_accrual_create(&zero).is_err());
        let mut fraction = accrual_input();
        fraction.total = "1.005".to_owned();
        assert!(validate_accrual_create(&fraction).is_err());
        let mut short = accrual_input();
        short.description = "ab".to_owned();
        assert!(validate_accrual_create(&short).is_err());
        let mut bad_frequency = accrual_input();
        bad_frequency.frequency = "weekly".to_owned();
        assert!(validate_accrual_create(&bad_frequency).is_err());
    }

    #[test]
    fn accrual_decision_validation_and_keys() {
        assert!(validate_accrual_decision(1, "Reviewed the schedule.").is_ok());
        assert!(validate_accrual_decision(0, "Reviewed the schedule.").is_err());
        assert!(validate_accrual_decision(1, "no").is_err());
        assert!(validate_accrual_decision(1, &"x".repeat(1001)).is_err());
        let body: Value =
            serde_json::from_str(&accrual_decision_body(2, "  Reviewed it.  ").expect("body"))
                .expect("json");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["reason"], "Reviewed it.");
        let nonce = "0123456789abcdef0123456789abcdef";
        let approve = accrual_decision_key(true, nonce).expect("approve key");
        let cancel = accrual_decision_key(false, nonce).expect("cancel key");
        assert!(valid_command_key(&approve) && valid_command_key(&cancel));
        assert_ne!(approve, cancel);
        assert_eq!(
            approve,
            accrual_decision_key(true, nonce).expect("deterministic")
        );
        assert!(accrual_decision_key(true, "short").is_none());
        assert!(accrual_create_key("short").is_none());
        assert!(accrual_prepare_key("short").is_none());
        assert!(accrual_post_key(nonce).is_some());
        assert_ne!(
            accrual_prepare_key(nonce).expect("prepare key"),
            accrual_post_key(nonce).expect("post key")
        );
    }

    #[test]
    fn accrual_http_create_and_decide_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"accrual-1","description":"Monthly rent accrual","status":"draft","version":1,"periodCount":12,"total":"1200.50"},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = accrual_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(<HttpFinancePort<Fake> as FinancePort>::create_accrual(
            &port,
            &accrual_input(),
            &key,
        ))
        .expect("created");
        assert_eq!(created.period_count, 12);
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(
                calls[0].0.ends_with("/finance/accrual-schedules"),
                "{}",
                calls[0].0
            );
            assert_eq!(calls[0].2, key);
            let body: Value = serde_json::from_str(&calls[0].1).expect("posted json");
            assert_eq!(body["debitAccountId"], "acct-debit");
        }
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port2 = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"sched-1","status":"active","version":2},"context":{}}"#
                    .to_owned(),
                seen: seen2.clone(),
            },
        );
        let key2 = accrual_decision_key(true, "0123456789abcdef0123456789abcdef").expect("key2");
        let decided = run(port2.approve_accrual("sched-1", 1, "Reviewed the schedule.", &key2))
            .expect("decided");
        assert_eq!(decided.status, "active");
        let calls2 = seen2.lock().expect("lock2");
        assert!(
            calls2[0]
                .0
                .ends_with("/finance/accrual-schedules/sched-1/approve"),
            "{}",
            calls2[0].0
        );
        assert_eq!(
            calls2[0].1,
            r#"{"expectedVersion":1,"reason":"Reviewed the schedule."}"#
        );
        assert_eq!(calls2[0].2, key2);
    }

    #[test]
    fn accrual_http_prepare_and_post_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"run-1","scheduleId":"sched-1","journalId":"journal-1","periodStart":"2025-01-01","periodEnd":"2025-01-31","amountMinor":10004,"status":"prepared","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = accrual_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_accrual_run("sched-1", &key)).expect("prepared");
        assert_eq!(prepared.journal_id, "journal-1");
        {
            let calls = seen.lock().expect("lock");
            assert!(
                calls[0]
                    .0
                    .ends_with("/finance/accrual-schedules/sched-1/prepare"),
                "{}",
                calls[0].0
            );
            assert_eq!(calls[0].1, "{}");
            assert_eq!(calls[0].2, key);
        }
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port2 = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-1","status":"posted","version":2,"journalId":"journal-1"},"context":{}}"#
                    .to_owned(),
                seen: seen2.clone(),
            },
        );
        let key2 = accrual_post_key("0123456789abcdef0123456789abcdef").expect("key2");
        let posted =
            run(port2.post_accrual_run("run-1", 1, "Posted after review.", &key2)).expect("posted");
        assert_eq!(posted.status, "posted");
        let calls2 = seen2.lock().expect("lock2");
        assert!(
            calls2[0].0.ends_with("/finance/accrual-runs/run-1/post"),
            "{}",
            calls2[0].0
        );
        assert_eq!(calls2[0].2, key2);
    }

    #[test]
    fn accrual_http_rejects_before_transport() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: "{}".to_owned(),
                seen: seen.clone(),
            },
        );
        let mut bad = accrual_input();
        bad.credit_account_id = bad.debit_account_id.clone();
        assert!(matches!(
            run(<HttpFinancePort<Fake> as FinancePort>::create_accrual(
                &port,
                &bad,
                &accrual_create_key("0123456789abcdef0123456789abcdef").expect("key")
            )),
            Err(FinanceError::Invalid(_))
        ));
        assert!(matches!(
            run(port.approve_accrual("sched-1", 1, "Reviewed.", "bad-key")),
            Err(FinanceError::Invalid(_))
        ));
        assert!(matches!(
            run(port.prepare_accrual_run(
                "  ",
                &accrual_prepare_key("0123456789abcdef0123456789abcdef").expect("key")
            )),
            Err(FinanceError::Invalid(_))
        ));
        assert_eq!(seen.lock().expect("lock").len(), 0);
    }

    #[test]
    fn accrual_workspace_default_is_unavailable_not_fabricated() {
        let error = run(SummaryOnly.get_accrual_workspace()).expect_err("default must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
        let error = run(SummaryOnly.create_accrual(
            &accrual_input(),
            &accrual_create_key("0123456789abcdef0123456789abcdef").expect("key"),
        ))
        .expect_err("default create must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    fn dimension_input() -> DimensionCreateInput {
        DimensionCreateInput {
            code: "branch".to_owned(),
            name: "  Branch  ".to_owned(),
            required: false,
            values: vec![
                DimensionValueInput {
                    code: " A ".to_owned(),
                    name: "Alpha".to_owned(),
                },
                DimensionValueInput {
                    code: "B".to_owned(),
                    name: "Beta".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn dimension_body_and_validation_mirror_server() {
        assert_eq!(
            dimension_body(&dimension_input()).expect("body"),
            r#"{"code":"branch","name":"Branch","required":false,"values":[{"code":"A","name":"Alpha"},{"code":"B","name":"Beta"}]}"#
        );
        let mut duplicate = dimension_input();
        duplicate.values[1].code = " A ".to_owned();
        assert!(validate_dimension(&duplicate).is_err());
        let mut bad_code = dimension_input();
        bad_code.code = "Branch".to_owned();
        assert!(validate_dimension(&bad_code).is_err());
        let mut spaced_code = dimension_input();
        spaced_code.code = " branch".to_owned();
        assert!(validate_dimension(&spaced_code).is_err());
        let mut empty_values = dimension_input();
        empty_values.values.clear();
        assert!(validate_dimension(&empty_values).is_err());
        let mut blank_name = dimension_input();
        blank_name.values[0].name = "   ".to_owned();
        assert!(validate_dimension(&blank_name).is_err());
        let mut long_name = dimension_input();
        long_name.name = "x".repeat(161);
        assert!(validate_dimension(&long_name).is_err());
    }

    #[test]
    fn dimension_key_uses_nonce_shape() {
        let key = dimension_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key), "{key}");
        assert_eq!(dimension_key("short"), None);
        assert_eq!(dimension_key("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"), None);
    }

    #[test]
    fn dimension_created_parses_and_rejects_mismatch() {
        let created = created_dimension_of(&serde_json::json!({
            "id": "dim-1",
            "status": "active",
            "version": 1
        }))
        .expect("created");
        assert_eq!(created.id, "dim-1");
        assert!(
            created_dimension_of(&serde_json::json!({
                "id": "dim-1",
                "status": "inactive",
                "version": 1
            }))
            .is_err()
        );
        assert!(
            created_dimension_of(&serde_json::json!({
                "id": "dim-1",
                "status": "active",
                "version": 2
            }))
            .is_err()
        );
    }

    #[test]
    fn dimension_http_create_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"dim-1","status":"active","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = dimension_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_dimension(&dimension_input(), &key)).expect("created");
        assert_eq!(created.status, "active");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].0.ends_with("/finance/dimensions"),
            "{}",
            calls[0].0
        );
        assert_eq!(calls[0].2, key);
        assert_eq!(
            calls[0].1,
            r#"{"code":"branch","name":"Branch","required":false,"values":[{"code":"A","name":"Alpha"},{"code":"B","name":"Beta"}]}"#
        );
    }

    #[test]
    fn dimension_http_rejects_before_transport_and_denies() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = dimension_key("0123456789abcdef0123456789abcdef").expect("key");
        let mut bad = dimension_input();
        bad.code = "Branch".to_owned();
        assert!(matches!(
            run(port.create_dimension(&bad, &key)),
            Err(FinanceError::Invalid(_))
        ));
        assert!(matches!(
            run(port.create_dimension(&dimension_input(), "bad-key")),
            Err(FinanceError::Invalid(_))
        ));
        assert_eq!(seen.lock().expect("lock").len(), 0);
        let denied = run(port.create_dimension(&dimension_input(), &key)).expect_err("denied");
        assert!(matches!(denied, FinanceError::Forbidden(_)), "{denied:?}");
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    fn year_input() -> YearClosingPrepareInput {
        YearClosingPrepareInput {
            chart_id: "chart-1".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2027-03-31".to_owned(),
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            reason: "Close the fiscal year now".to_owned(),
        }
    }

    fn year_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "packages": [],
                "closings": [{
                    "id": "closing-1",
                    "company_id": "company-1",
                    "chart_id": "chart-1",
                    "profile_id": "profile-1",
                    "profile_version": 1,
                    "start_date": "2026-04-01",
                    "end_date": "2027-03-31",
                    "period_id": "period-1",
                    "retained_earnings_account_id": "account-1",
                    "source_revision": 3,
                    "source_fingerprint": "a".repeat(64),
                    "snapshot_json": "{}",
                    "profit_minor": 12500,
                    "status": "draft",
                    "journal_id": null,
                    "reason": "Close the fiscal year now",
                    "prepared_by": "user-1",
                    "reviewed_by": null,
                    "review_reason": null,
                    "reviewed_at": null,
                    "version": 1,
                    "created_at": 10,
                    "updated_at": 10
                }],
                "accounts": [
                    {"id": "account-1", "code": "3200", "name": "Retained earnings", "category": "equity", "status": "active"},
                    {"id": "account-2", "code": "4000", "name": "Revenue", "category": "revenue", "status": "active"}
                ]
            },
            "context": {"role": "accountant", "userId": "user-2", "permissions": ["finance.read", "finance.write", "finance.approve"]}
        })
        .to_string()
    }

    #[test]
    fn year_workspace_parses_rows_and_rejects_malformed() {
        let body = year_workspace_body();
        let workspace = year_closing_workspace_of(
            &data(&body),
            "chart-1",
            access_of_body(&body).expect("access"),
            context_user_id(&body),
        )
        .expect("workspace");
        assert_eq!(workspace.closings.len(), 1);
        assert_eq!(workspace.closings[0].profit_minor, 12500);
        assert_eq!(workspace.closings[0].journal_id, None);
        assert_eq!(workspace.closings[0].prepared_by, "user-1");
        assert_eq!(workspace.accounts.len(), 2);
        assert!(workspace.access.read && workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("user-2"));
        let mut bad = data(&body);
        bad["closings"][0]["status"] = serde_json::json!("bogus");
        assert!(matches!(
            year_closing_workspace_of(&bad, "chart-1", Access::none(), None)
                .expect_err("bad status"),
            FinanceError::Unavailable(_)
        ));
        let mut wrong_chart = data(&body);
        wrong_chart["closings"][0]["chart_id"] = serde_json::json!("chart-2");
        assert!(matches!(
            year_closing_workspace_of(&wrong_chart, "chart-1", Access::none(), None)
                .expect_err("wrong chart"),
            FinanceError::Unavailable(_)
        ));
        let mut missing = data(&body);
        missing.as_object_mut().expect("object").remove("accounts");
        assert!(matches!(
            year_closing_workspace_of(&missing, "chart-1", Access::none(), None)
                .expect_err("missing accounts"),
            FinanceError::Unavailable(_)
        ));
    }

    struct YearGetFake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for YearGetFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    #[test]
    fn year_workspace_gets_chart_query_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            YearGetFake {
                status: 200,
                body: year_workspace_body(),
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_year_closing_workspace("chart-1")).expect("workspace");
        assert_eq!(workspace.closings.len(), 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/year-closings?chartId=chart-1"));
        assert!(matches!(
            run(port.get_year_closing_workspace("  ")).expect_err("empty chart"),
            FinanceError::Invalid(_)
        ));
    }

    #[test]
    fn year_prepare_body_validation_and_key() {
        let input = year_input();
        assert_eq!(
            year_closing_prepare_body(&input).expect("body"),
            r#"{"chartId":"chart-1","endDate":"2027-03-31","periodId":"period-1","reason":"Close the fiscal year now","retainedEarningsAccountId":"account-1","startDate":"2026-04-01"}"#
        );
        let mut short_reason = year_input();
        short_reason.reason = "Too short".to_owned();
        assert!(year_closing_prepare_body(&short_reason).is_err());
        let mut same_range = year_input();
        same_range.end_date = same_range.start_date.clone();
        assert!(year_closing_prepare_body(&same_range).is_err());
        let mut bad_date = year_input();
        bad_date.start_date = "2026-02-30".to_owned();
        assert!(year_closing_prepare_body(&bad_date).is_err());
        let mut no_period = year_input();
        no_period.period_id = String::new();
        assert!(year_closing_prepare_body(&no_period).is_err());
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert!(year_closing_prepare_key("short").is_none());
    }

    #[test]
    fn year_decision_body_key_and_action() {
        assert_eq!(
            year_closing_decision_body(1, "  Independent review complete  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Independent review complete"}"#
        );
        assert!(year_closing_decision_body(0, "Independent review complete").is_err());
        assert!(year_closing_decision_body(1, "Short").is_err());
        let nonce = "0123456789abcdef0123456789abcdef";
        let post = year_closing_decision_key("post", nonce).expect("post key");
        let reject = year_closing_decision_key("reject", nonce).expect("reject key");
        let cancel = year_closing_decision_key("cancel", nonce).expect("cancel key");
        assert_ne!(post, reject);
        assert_ne!(reject, cancel);
        assert!(year_closing_decision_key("bogus", nonce).is_none());
        assert!(year_closing_decision_key("post", "short").is_none());
        assert_eq!(year_action(" post "), Some("post"));
        assert_eq!(year_action("bogus"), None);
    }

    #[test]
    fn year_prepare_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let body = format!(
            r#"{{"data":{{"id":"closing-1","status":"draft","version":1,"profitMinor":12500,"sourceFingerprint":"{}"}},"context":{{}}}}"#,
            "a".repeat(64)
        );
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body,
                seen: seen.clone(),
            },
        );
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_year_closing(&year_input(), &key)).expect("prepared");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.profit_minor, 12500);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/year-closings"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["chartId"], "chart-1");
        assert_eq!(sent["retainedEarningsAccountId"], "account-1");
    }

    #[test]
    fn year_prepare_rejections_stay_local_and_denied() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"No write permission."}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.prepare_year_closing(&year_input(), &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        let mut bad = year_input();
        bad.reason = "Short".to_owned();
        assert!(matches!(
            run(port.prepare_year_closing(&bad, &key)).expect_err("invalid stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn year_decide_posts_each_action_and_rejects_mismatch() {
        for (action, status, journal) in [
            ("post", "posted", r#""journal-1""#),
            ("reject", "rejected", "null"),
            ("cancel", "cancelled", "null"),
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: format!(
                        r#"{{"data":{{"id":"closing-1","status":"{status}","version":2,"profitMinor":12500,"journalId":{journal}}},"context":{{}}}}"#
                    ),
                    seen: seen.clone(),
                },
            );
            let key =
                year_closing_decision_key(action, "0123456789abcdef0123456789abcdef").expect("key");
            let decided = run(port.decide_year_closing(
                "closing-1",
                action,
                1,
                "Independent review complete",
                &key,
            ))
            .expect("decided");
            assert_eq!(decided.status, status);
            assert_eq!(decided.version, 2);
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(
                calls[0]
                    .0
                    .ends_with(&format!("/finance/year-closings/closing-1/{action}"))
            );
            assert_eq!(calls[0].2, key);
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"closing-1","status":"posted","version":2,"profitMinor":12500,"journalId":null},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key =
            year_closing_decision_key("post", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.decide_year_closing(
                "closing-1",
                "post",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("posted without journal is malformed"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(port.decide_year_closing(
                "closing-1",
                "bogus",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("bogus action stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn year_defaults_unavailable_not_fabricated() {
        let key = year_closing_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.get_year_closing_workspace("chart-1")).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_year_closing(&year_input(), &key))
                .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_year_closing(
                "closing-1",
                "post",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }

    fn profile_input() -> AccountingProfilePrepareInput {
        AccountingProfilePrepareInput {
            statutory_chart_id: "chart-1".to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            eligibility_evidence: "Thai NPAEs eligibility confirmed".to_owned(),
            policy_evidence: "Company accounting policies approved.".to_owned(),
        }
    }

    fn profile_row_body() -> String {
        r#"{"id":"profile-1","company_id":"company-1","statutory_chart_id":"chart-1","chart_name":"Main ledger","base_currency":"THB","standard":"TFRS for NPAEs","fiscal_start_month":1,"effective_date":"2026-01-01","eligibility_evidence":"Thai NPAEs eligibility confirmed","policy_evidence":"Company accounting policies approved.","tax_basis":"current_tax","inventory_policy":"moving_average","depreciation_policy":"straight_line","status":"draft","version":1,"prepared_by":"preparer-1","reviewed_by":null,"review_reason":null,"created_at":1700000000,"reviewed_at":null}"#.to_owned()
    }

    struct ProfileGetFake {
        profiles: String,
        charts: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for ProfileGetFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            let body = if url.ends_with("/finance/accounting-profiles") {
                self.profiles.clone()
            } else {
                self.charts.clone()
            };
            Ok(TransportResponse { status: 200, body })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    #[test]
    fn profile_workspace_gets_profiles_and_charts_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let profiles = format!(
            r#"{{"data":[{}],"context":{{"userId":"reviewer-1","role":"accountant","permissions":["finance.read","finance.write","finance.approve"]}}}}"#,
            profile_row_body()
        );
        let charts = r#"{"data":[{"id":"chart-1","name":"Main ledger","base_currency":"THB","status":"active"},{"id":"chart-2","name":"Old ledger","base_currency":"THB","status":"archived"}]}"#.to_owned();
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles,
                charts,
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_accounting_profile_workspace()).expect("workspace");
        assert_eq!(workspace.profiles.len(), 1);
        assert_eq!(workspace.profiles[0].chart_name, "Main ledger");
        assert_eq!(workspace.profiles[0].prepared_by, "preparer-1");
        assert_eq!(workspace.charts.len(), 1);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        assert!(workspace.access.write && workspace.access.approve);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 2);
        assert!(calls[0].ends_with("/finance/accounting-profiles"));
        assert!(calls[1].ends_with("/finance/charts"));
    }

    #[test]
    fn profile_workspace_rejects_malformed_rows() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let bad = profile_row_body().replace(r#""fiscal_start_month":1"#, r#""fiscal_start_month":13"#);
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            ProfileGetFake {
                profiles: format!(r#"{{"data":[{bad}]}}"#),
                charts: r#"{"data":[]}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        assert!(matches!(
            run(port.get_accounting_profile_workspace()).expect_err("malformed month"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn profile_prepare_body_validation_and_key() {
        let input = profile_input();
        assert_eq!(
            profile_prepare_body(&input).expect("body"),
            r#"{"depreciationPolicy":"straight_line","effectiveDate":"2026-01-01","eligibilityEvidence":"Thai NPAEs eligibility confirmed","fiscalStartMonth":1,"inventoryPolicy":"moving_average","policyEvidence":"Company accounting policies approved.","standard":"TFRS for NPAEs","statutoryChartId":"chart-1","taxBasis":"current_tax"}"#
        );
        let mut bad_month = profile_input();
        bad_month.fiscal_start_month = 13;
        assert!(profile_prepare_body(&bad_month).is_err());
        let mut bad_date = profile_input();
        bad_date.effective_date = "2026-02-30".to_owned();
        assert!(profile_prepare_body(&bad_date).is_err());
        let mut short_evidence = profile_input();
        short_evidence.eligibility_evidence = "Short".to_owned();
        assert!(profile_prepare_body(&short_evidence).is_err());
        let mut no_chart = profile_input();
        no_chart.statutory_chart_id = String::new();
        assert!(profile_prepare_body(&no_chart).is_err());
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert!(profile_prepare_key("short").is_none());
    }

    #[test]
    fn profile_decision_body_key_and_action() {
        assert_eq!(
            profile_decision_body(1, "  Independent review complete  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Independent review complete"}"#
        );
        assert!(profile_decision_body(0, "Independent review complete").is_err());
        assert!(profile_decision_body(1, "Short").is_err());
        let nonce = "0123456789abcdef0123456789abcdef";
        let approve = profile_decision_key("approve", nonce).expect("approve key");
        let reject = profile_decision_key("reject", nonce).expect("reject key");
        assert_ne!(approve, reject);
        assert!(profile_decision_key("bogus", nonce).is_none());
        assert!(profile_decision_key("approve", "short").is_none());
        assert_eq!(profile_action(" approve "), Some("approve"));
        assert_eq!(profile_action("post"), None);
    }

    #[test]
    fn profile_prepare_posts_body_and_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"accounting-profile-key-1","status":"draft","version":1},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_accounting_profile(&profile_input(), &key)).expect("prepared");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/accounting-profiles"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["statutoryChartId"], "chart-1");
        assert_eq!(sent["standard"], "TFRS for NPAEs");
        assert_eq!(sent["taxBasis"], "current_tax");
        assert_eq!(sent["inventoryPolicy"], "moving_average");
        assert_eq!(sent["depreciationPolicy"], "straight_line");
    }

    #[test]
    fn profile_prepare_rejections_stay_local_and_denied() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No write permission."}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.prepare_accounting_profile(&profile_input(), &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        let mut bad = profile_input();
        bad.policy_evidence = "Short".to_owned();
        assert!(matches!(
            run(port.prepare_accounting_profile(&bad, &key)).expect_err("invalid stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn profile_decide_posts_each_action_and_rejects_mismatch() {
        for (action, status) in [("approve", "approved"), ("reject", "rejected")] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: format!(
                        r#"{{"data":{{"id":"profile-1","status":"{status}","version":2}},"context":{{}}}}"#
                    ),
                    seen: seen.clone(),
                },
            );
            let key = profile_decision_key(action, "0123456789abcdef0123456789abcdef").expect("key");
            let decided = run(port.decide_accounting_profile(
                "profile-1",
                action,
                1,
                "Independent review complete",
                &key,
            ))
            .expect("decided");
            assert_eq!(decided.status, status);
            assert_eq!(decided.version, 2);
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0]
                .0
                .ends_with(&format!("/finance/accounting-profiles/profile-1/{action}")));
            assert_eq!(calls[0].2, key);
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"profile-1","status":"approved","version":3},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = profile_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.decide_accounting_profile(
                "profile-1",
                "approve",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("wrong version is malformed"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(port.decide_accounting_profile(
                "profile-1",
                "post",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("bogus action stays local"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn profile_defaults_unavailable_not_fabricated() {
        let key = profile_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.get_accounting_profile_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_accounting_profile(&profile_input(), &key))
                .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_accounting_profile(
                "profile-1",
                "approve",
                1,
                "Independent review complete",
                &key,
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }

    fn period_input() -> PeriodCreateInput {
        PeriodCreateInput {
            name: "  April 2026  ".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2026-04-30".to_owned(),
        }
    }

    fn period_workspace_body() -> String {
        r#"{"data":{"period":{"id":"period-1","company_id":"company-1","name":"April 2026","start_date":"2026-04-01","end_date":"2026-04-30","state":"closing","close_version":2,"closed_by":null,"closed_at":null,"created_at":1700000000,"close_started_by":"preparer-1","reconciliation_hash":"hash-1"},"readiness":{"draftJournals":0,"draftInvoices":0,"unmatchedBank":0,"openManufacturing":0,"pendingCalculations":0},"pendingTax":1,"pendingSourceTasks":2,"supplierBills":3,"supplierBank":4,"refunds":5,"reconciliations":[{"kind":"bank","accountId":"acct-1","accountCode":"1000","accountName":"Cash","chartName":"Main","currency":"THB","ledgerMinor":500,"sourceMinor":400,"differenceMinor":100,"source":{}}],"vat":{"profileId":"profile-1","chartId":"chart-1","effectiveDate":"2026-01-01","endDate":"2026-04-30","rows":[],"missing":0,"pendingCorrections":0,"ready":true},"reconciliationReady":false,"blockers":4},"context":{"userId":"reviewer-1","role":"accountant","permissions":["finance.read","finance.write","finance.approve"]}}"#
            .to_owned()
    }

    #[test]
    fn period_workspace_parses_rows_and_rejects_malformed() {
        let body = period_workspace_body();
        let parsed = data_of(&body).expect("envelope");
        let workspace = period_close_workspace_of(
            &parsed,
            "period-1",
            Access::none(),
            Some("reviewer-1".to_owned()),
        )
        .expect("workspace");
        assert_eq!(workspace.period.state, "closing");
        assert_eq!(workspace.period.close_version, 2);
        assert_eq!(workspace.period.close_started_by.as_deref(), Some("preparer-1"));
        assert_eq!(workspace.period.closed_by, None);
        assert_eq!(workspace.pending_tax, 1);
        assert_eq!(workspace.pending_source_tasks, 2);
        assert_eq!(workspace.supplier_bills, 3);
        assert_eq!(workspace.supplier_bank, 4);
        assert_eq!(workspace.refunds, 5);
        assert_eq!(workspace.reconciliations.len(), 1);
        assert_eq!(workspace.reconciliations[0].difference_minor, 100);
        assert_eq!(workspace.vat_ready, Some(true));
        assert!(!workspace.reconciliation_ready);
        assert_eq!(workspace.blockers, 4);
        assert!(period_close_workspace_of(&parsed, "period-2", Access::none(), None).is_err());
        let mut split = parsed.clone();
        split["blockers"] = Value::from(3);
        assert!(period_close_workspace_of(&split, "period-1", Access::none(), None).is_err());
        let mut bad_state = parsed.clone();
        bad_state["period"]["state"] = Value::from("archived");
        assert!(period_close_workspace_of(&bad_state, "period-1", Access::none(), None).is_err());
        let mut negative = parsed.clone();
        negative["readiness"]["draftJournals"] = Value::from(-1);
        assert!(period_close_workspace_of(&negative, "period-1", Access::none(), None).is_err());
    }

    #[test]
    fn period_bodies_and_validation_mirror_server() {
        assert_eq!(
            period_create_body(&period_input()).expect("create body"),
            r#"{"endDate":"2026-04-30","name":"April 2026","startDate":"2026-04-01"}"#
        );
        assert_eq!(
            period_cancel_body(2, "  Preparation was premature  ").expect("cancel body"),
            r#"{"expectedVersion":2,"reason":"Preparation was premature"}"#
        );
        assert_eq!(
            period_proof_body(2, "  Reviewed ledgers and evidence  ").expect("proof body"),
            r#"{"expectedVersion":2,"proof":"Reviewed ledgers and evidence"}"#
        );
        let mut long_name = period_input();
        long_name.name = "x".repeat(101);
        assert!(validate_period_create(&long_name).is_err());
        let mut blank_name = period_input();
        blank_name.name = "   ".to_owned();
        assert!(validate_period_create(&blank_name).is_err());
        let mut reversed = period_input();
        reversed.end_date = "2026-03-31".to_owned();
        assert!(validate_period_create(&reversed).is_err());
        let mut bad_date = period_input();
        bad_date.start_date = "2026-02-30".to_owned();
        assert!(validate_period_create(&bad_date).is_err());
        assert!(validate_period_cancel(0, "Valid reason here").is_err());
        assert!(validate_period_cancel(1, "  ab ").is_err());
        assert!(validate_period_cancel(1, "\u{1F600}\u{1F600}").is_err());
        assert!(validate_period_cancel(1, "\u{1F600}\u{1F600}\u{1F600}").is_ok());
        assert!(validate_period_proof(1, "   ").is_err());
        assert!(validate_period_proof(1, &"x".repeat(2001)).is_err());
        assert!(validate_period_proof(1, &"x".repeat(2000)).is_ok());
        assert!(validate_period_proof(0, "Evidence recorded").is_err());
    }

    #[test]
    fn period_keys_use_nonce_shape() {
        for action in ["begin", "cancel", "close", "reopen"] {
            let key = period_decision_key(action, "0123456789abcdef0123456789abcdef")
                .expect("decision key");
            assert!(valid_command_key(&key), "{key}");
        }
        let create = period_create_key("0123456789abcdef0123456789abcdef").expect("create key");
        assert!(valid_command_key(&create), "{create}");
        assert!(period_decision_key("bogus", "0123456789abcdef0123456789abcdef").is_none());
        assert!(period_decision_key("close", "short").is_none());
        assert!(period_create_key("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_none());
        assert_eq!(period_action(" close "), Some("close"));
        assert_eq!(period_action("bogus"), None);
    }

    #[test]
    fn period_result_parses_and_rejects_mismatch() {
        let closing = serde_json::json!({
            "id": "period-1",
            "state": "closing",
            "version": 1,
            "reconciliationHash": "hash-1",
            "readiness": {
                "draftJournals": 0,
                "draftInvoices": 0,
                "unmatchedBank": 0,
                "openManufacturing": 0,
                "pendingCalculations": 0
            },
            "reconciliations": []
        });
        let begun = period_close_result_of(&closing, "period-1", "begin", None).expect("begun");
        assert_eq!(begun.state, "closing");
        assert_eq!(begun.version, 1);
        assert!(period_close_result_of(&closing, "period-1", "close", Some(1)).is_err());
        assert!(period_close_result_of(&closing, "period-2", "begin", None).is_err());
        assert!(period_close_result_of(&closing, "period-1", "bogus", None).is_err());
    }

    struct PeriodGetFake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for PeriodGetFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    #[test]
    fn period_workspace_http_gets_workspace_and_parses() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        );
        let workspace = run(port.get_period_close_workspace("period-1")).expect("workspace");
        assert_eq!(workspace.period.id, "period-1");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/periods/period-1/workspace"));
    }

    #[test]
    fn period_http_create_begin_cancel_close_reopen_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"period-new","name":"April 2026","startDate":"2026-04-01","endDate":"2026-04-30","state":"open","companyId":"company-1","version":0},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let create_key = period_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_period(&period_input(), &create_key)).expect("created");
        assert_eq!(created.state, "open");
        assert_eq!(created.id, "period-new");
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/periods"));
            assert_eq!(calls[0].2, create_key);
            assert_eq!(
                calls[0].1,
                r#"{"endDate":"2026-04-30","name":"April 2026","startDate":"2026-04-01"}"#
            );
        }
        for (action, state, version) in [
            ("begin", "closing", 1),
            ("cancel", "open", 3),
            ("close", "closed", 3),
            ("reopen", "open", 3),
        ] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let result_body = format!(
                r#"{{"data":{{"id":"period-1","state":"{state}","version":{version},"reconciliationHash":"hash-1","readiness":{{"draftJournals":0,"draftInvoices":0,"unmatchedBank":0,"openManufacturing":0,"pendingCalculations":0}},"reconciliations":[]}},"context":{{}}}}"#
            );
            let port = HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Fake {
                    status: 200,
                    body: result_body,
                    seen: seen.clone(),
                },
            );
            let key = period_decision_key(action, "0123456789abcdef0123456789abcdef")
                .expect("decision key");
            let decided = match action {
                "begin" => run(port.begin_period_close("period-1", &key)).expect("begun"),
                "cancel" => run(port.cancel_period_close(
                    "period-1",
                    2,
                    "Preparation was premature",
                    &key,
                ))
                .expect("cancelled"),
                "close" => run(port.close_period(
                    "period-1",
                    "Reviewed ledgers and evidence",
                    2,
                    &key,
                ))
                .expect("closed"),
                _ => run(port.reopen_period(
                    "period-1",
                    "Reviewed ledgers and evidence",
                    2,
                    &key,
                ))
                .expect("reopened"),
            };
            assert_eq!(decided.state, state);
            assert_eq!(decided.version, version);
            let suffix = match action {
                "begin" => "/finance/periods/period-1/begin-close",
                "cancel" => "/finance/periods/period-1/cancel-close",
                "close" => "/finance/periods/period-1/close",
                _ => "/finance/periods/period-1/reopen",
            };
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with(suffix), "{}", calls[0].0);
            assert_eq!(calls[0].2, key);
            if action == "begin" {
                assert_eq!(calls[0].1, "");
            } else if action == "cancel" {
                assert_eq!(
                    calls[0].1,
                    r#"{"expectedVersion":2,"reason":"Preparation was premature"}"#
                );
            } else {
                assert_eq!(
                    calls[0].1,
                    r#"{"expectedVersion":2,"proof":"Reviewed ledgers and evidence"}"#
                );
            }
        }
    }

    #[test]
    fn period_http_rejects_before_transport_and_denies() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No write permission."}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = period_decision_key("close", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(port.close_period("period-1", "  ", 2, &key)).expect_err("blank proof"),
            FinanceError::Invalid(_)
        ));
        assert!(matches!(
            run(port.close_period("period-1", "Reviewed evidence", 2, "bad-key"))
                .expect_err("bad key"),
            FinanceError::Invalid(_)
        ));
        assert!(matches!(
            run(port.cancel_period_close(" ", 2, "Preparation was premature", &key))
                .expect_err("blank id"),
            FinanceError::Invalid(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 0);
        assert!(matches!(
            run(port.close_period("period-1", "Reviewed evidence", 2, &key))
                .expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    #[test]
    fn period_defaults_unavailable_not_fabricated() {
        let key = period_decision_key("begin", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(matches!(
            run(SummaryOnly.list_periods_all()).expect_err("default list"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_period_close_workspace("period-1"))
                .expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.create_period(
                &period_input(),
                &period_create_key("0123456789abcdef0123456789abcdef").expect("key")
            ))
            .expect_err("default create"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.begin_period_close("period-1", &key))
                .expect_err("default begin"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.close_period("period-1", "Reviewed evidence", 2, &key))
                .expect_err("default close"),
            FinanceError::Unavailable(_)
        ));
    }

    fn calc_engine_body() -> String {
        serde_json::json!({
            "data": {
                "runs": [{
                    "id": "run-1", "kind": "allocation", "status": "prepared", "version": 1,
                    "currency": "THB", "currency_scale": 2, "policy_id": null,
                    "policy_version": 1, "period_id": "period-1", "source_hash": "hash-1",
                    "prepared_by": "preparer-1", "reviewed_by": null, "approved_by": null,
                    "journal_id": null
                }],
                "counts": [{"kind": "allocation", "status": "prepared", "count": 1}],
                "periods": [{
                    "id": "period-1", "name": "April 2026", "start_date": "2026-04-01",
                    "end_date": "2026-04-30", "state": "open"
                }],
                "labels": {
                    "allocation": "Allocation", "cash_flow": "Cash flow",
                    "consolidation": "NCI / Equity / Goodwill",
                    "thai_statutory": "Thai statutory",
                    "manufacturing_cost": "Manufacturing cost",
                    "reconciliation": "Reconciliation"
                }
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    fn calc_detail_body(status: &str, version: i64, engine: &str) -> String {
        serde_json::json!({
            "data": {
                "id": "run-1", "kind": "allocation", "status": status, "version": version,
                "currency": "THB", "currency_scale": 2, "policy_id": null,
                "policy_version": 1, "period_id": "period-1", "source_hash": "hash-1",
                "prepared_by": "preparer-1", "reviewed_by": null, "approved_by": null,
                "journal_id": null,
                "input": {"total": "100.00"},
                "result": {"allocated": {}},
                "explanation": {"engine": engine},
                "events": [{
                    "id": "evt-1", "run_id": "run-1", "version": 1, "action": "prepare",
                    "actor_id": "preparer-1", "reason": "Prepared allocation",
                    "result_hash": "hash-1", "created_at": 1700000000_i64
                }]
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    #[test]
    fn calc_engine_workspace_http_parse_and_shape() {
        let (port, seen) = get_port(vec![reply(&calc_engine_body())]);
        let workspace = run(port.get_engine_workspace()).expect("workspace");
        assert_eq!(workspace.runs.len(), 1);
        assert_eq!(workspace.runs[0].kind, "allocation");
        assert_eq!(workspace.runs[0].prepared_by, "preparer-1");
        assert_eq!(workspace.runs[0].period_id.as_deref(), Some("period-1"));
        assert_eq!(workspace.counts.len(), 1);
        assert_eq!(workspace.counts[0].count, 1);
        assert_eq!(workspace.periods.len(), 1);
        assert_eq!(workspace.labels.len(), 6);
        assert_eq!(workspace.labels[0].kind, "allocation");
        assert_eq!(workspace.labels[0].label, "Allocation");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/engines"));
    }

    #[test]
    fn calc_engine_workspace_malformed_and_denied() {
        let mut bad: Value = serde_json::from_str(&calc_engine_body()).expect("body");
        bad["data"]["runs"][0]["kind"] = Value::String("bogus".into());
        let (port, _) = get_port(vec![reply(&bad.to_string())]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("bad kind"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_labels: Value = serde_json::from_str(&calc_engine_body()).expect("body");
        bad_labels["data"]["labels"]["allocation"] = Value::String(String::new());
        let (port, _) = get_port(vec![reply(&bad_labels.to_string())]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("bad labels"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![err_reply(403, "FINANCE_PERMISSION_REQUIRED", "Finance read permission is required.")]);
        assert!(matches!(
            run(port.get_engine_workspace()).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
    }

    #[test]
    fn calc_detail_http_parse_not_found_and_generic_404() {
        let (port, seen) = get_port(vec![reply(&calc_detail_body("reviewed", 2, "allocation-v1"))]);
        let detail = run(port.get_calc_detail("run-1")).expect("read").expect("found");
        assert_eq!(detail.run.status, "reviewed");
        assert_eq!(detail.run.version, 2);
        assert_eq!(detail.engine.as_deref(), Some("allocation-v1"));
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].action, "prepare");
        assert_eq!(detail.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/calculation-runs/run-1"));
        let (port, _) = get_port(vec![err_reply(404, "CALCULATION_NOT_FOUND", "Calculation run not found.")]);
        assert_eq!(run(port.get_calc_detail("run-1")).expect("missing"), None);
        let (port, _) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert!(run(port.get_calc_detail("run-1")).is_err());
    }

    #[test]
    fn calc_decide_http_posts_exact_shape() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-1","status":"reviewed","version":2},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_decision_key("review", "0123456789abcdef0123456789abcdef").expect("key");
        let decided = run(port.decide_calc("run-1", "review", 1, "  Reviewed the allocation now  ", &key)).expect("decided");
        assert_eq!(decided.status, "reviewed");
        assert_eq!(decided.version, 2);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/calculation-runs/run-1/review"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Reviewed the allocation now"}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn calc_decide_rejects_before_transport_denies_and_bad_receipt() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 403,
                body: r#"{"error":{"code":"PERMISSION_REQUIRED","message":"No access."}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = calc_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key");
        for outcome in [
            run(port.decide_calc("run-1", "approve", 1, "  ", &key)),
            run(port.decide_calc("run-1", "approve", 1, "ab", &key)),
            run(port.decide_calc("run-1", "approve", 0, "Reviewed the allocation now", &key)),
            run(port.decide_calc(" ", "approve", 1, "Reviewed the allocation now", &key)),
            run(port.decide_calc("run-1", "post", 1, "Reviewed the allocation now", &key)),
            run(port.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", "bad-key")),
        ] {
            assert!(matches!(outcome, Err(FinanceError::Invalid(_))));
        }
        assert_eq!(seen.lock().expect("lock").len(), 0);
        assert!(matches!(
            run(port.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", &key)).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
        assert_eq!(seen.lock().expect("lock").len(), 1);
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-1","status":"reviewed","version":2},"context":{}}"#.to_owned(),
                seen: seen2,
            },
        );
        assert!(matches!(
            run(wrong.decide_calc("run-1", "approve", 1, "Reviewed the allocation now", &key)).expect_err("wrong status"),
            FinanceError::Unavailable(_)
        ));
    }

    fn asset_prepare_input() -> AssetPolicyPrepareInput {
        AssetPolicyPrepareInput {
            asset_id: "asset-1".to_owned(),
            expected_version: 3,
            parent_id: None,
            parent_version: None,
            effective_date: None,
            adopt_legacy: None,
            books: vec![
                AssetPolicyBookInput {
                    chart_id: "chart-1".to_owned(),
                    method: "straight_line".to_owned(),
                    annual_rate_bps: None,
                    total_units: None,
                },
                AssetPolicyBookInput {
                    chart_id: "chart-2".to_owned(),
                    method: "declining_balance".to_owned(),
                    annual_rate_bps: Some(2000),
                    total_units: None,
                },
            ],
            dimensions: vec![("region".to_owned(), "central".to_owned())],
            reason: "Reviewed useful life and residual now".to_owned(),
        }
    }

    fn asset_workspace_body() -> String {
        let content = serde_json::json!({
            "assetId": "asset-1",
            "expectedVersion": 3,
            "books": [
                {"chartId": "chart-1", "policy": {"method": "straight_line"}},
                {"chartId": "chart-2", "policy": {"method": "units_of_production", "totalUnits": 10000}}
            ],
            "dimensions": {"region": "central"},
            "reason": "Reviewed useful life and residual now"
        });
        let basis = serde_json::json!({
            "ordinal": 4,
            "throughDate": "2026-04-30",
            "books": [{"chartId": "chart-1", "accumulated": "40.00", "units": 0}]
        });
        let result = serde_json::json!({
            "ordinal": 5,
            "units": 0,
            "books": [{"chartId": "chart-1", "amount": "10.00", "accumulated": "50.00", "units": 0}]
        });
        serde_json::json!({
            "data": {
                "policies": [{
                    "id": "pol-1", "company_id": "co-1", "asset_id": "asset-1",
                    "parent_id": null, "version": 1, "status": "active",
                    "content_json": content.to_string(), "source_hash": "hash-1",
                    "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                    "reason": "Reviewed useful life and residual now",
                    "basis_json": basis.to_string(), "created_at": 1, "updated_at": 2
                }],
                "runs": [{
                    "id": "run-1", "company_id": "co-1", "asset_id": "asset-1",
                    "policy_id": "pol-1", "ordinal": 5, "entry_date": "2026-05-31",
                    "version": 2, "status": "posted", "input_json": "{}",
                    "result_json": result.to_string(), "source_hash": "hash-2",
                    "journal_ids_json": "[{\"id\":\"journal-1\",\"sourceType\":\"asset_policy\"}]",
                    "reversal_ids_json": "[]",
                    "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                    "reason": "Monthly depreciation", "created_at": 3, "updated_at": 4
                }],
                "assets": [{
                    "id": "asset-1", "company_id": "co-1", "asset_number": "A-1",
                    "name": "Machine", "account_id": "acct-1", "chart_id": "chart-1",
                    "currency": "THB", "status": "in_service", "version": 3,
                    "in_service_date": "2026-01-15", "accumulated_depreciation_minor": 4000,
                    "completed_depreciation_months": 4
                }],
                "books": [
                    {"id": "chart-1", "name": "Primary", "primary_chart_id": null},
                    {"id": "chart-2", "name": "Secondary", "primary_chart_id": "chart-1"}
                ],
                "periods": [{
                    "id": "period-1", "name": "May 2026",
                    "start_date": "2026-05-01", "end_date": "2026-05-31"
                }]
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    #[test]
    fn asset_workspace_http_parse_and_shape() {
        let (port, seen) = get_port(vec![reply(&asset_workspace_body())]);
        let workspace = run(port.get_asset_policy_workspace()).expect("workspace");
        assert_eq!(workspace.policies.len(), 1);
        let policy = &workspace.policies[0];
        assert_eq!(policy.status, "active");
        assert_eq!(policy.content.asset_id, "asset-1");
        assert_eq!(policy.content.books.len(), 2);
        assert_eq!(policy.content.books[1].method, "units_of_production");
        assert_eq!(policy.content.books[1].total_units, Some(10000));
        assert!(policy.content.uses_units());
        assert_eq!(policy.content.dimensions.len(), 1);
        let basis = policy.basis.as_ref().expect("basis");
        assert_eq!(basis.ordinal, 4);
        assert_eq!(basis.books[0].accumulated, "40.00");
        assert_eq!(workspace.runs.len(), 1);
        assert_eq!(workspace.runs[0].result.books[0].amount, "10.00");
        assert_eq!(workspace.runs[0].journal_ids, vec!["journal-1".to_owned()]);
        assert!(workspace.runs[0].reversal_ids.is_empty());
        assert_eq!(workspace.assets.len(), 1);
        assert_eq!(workspace.assets[0].chart_id, "chart-1");
        assert_eq!(workspace.assets[0].completed_depreciation_months, 4);
        assert_eq!(workspace.books[1].primary_chart_id.as_deref(), Some("chart-1"));
        assert_eq!(workspace.periods[0].state, "open");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/asset-policies"));
    }

    #[test]
    fn asset_workspace_malformed_and_denied() {
        let mut bad: Value = serde_json::from_str(&asset_workspace_body()).expect("body");
        let content = bad["data"]["policies"][0]["content_json"]
            .as_str()
            .expect("content");
        let mut parsed: Value = serde_json::from_str(content).expect("content json");
        parsed["books"][0]["policy"] = serde_json::json!({"method": "bogus"});
        bad["data"]["policies"][0]["content_json"] = Value::String(parsed.to_string());
        let (port, _) = get_port(vec![reply(&bad.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("bad method"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_asset: Value = serde_json::from_str(&asset_workspace_body()).expect("body");
        bad_asset["data"]["assets"][0]["status"] = Value::String("draft".into());
        let (port, _) = get_port(vec![reply(&bad_asset.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("bad asset"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
    }

    #[test]
    fn asset_prepare_http_posts_exact_shape() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"pol-2","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_asset_policy(&asset_prepare_input(), &key))
            .expect("prepared");
        assert_eq!(prepared.id, "pol-2");
        assert_eq!(prepared.status, "draft");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/asset-policies"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "assetId": "asset-1",
                "expectedVersion": 3,
                "books": [
                    {"chartId": "chart-1", "policy": {"method": "straight_line"}},
                    {"chartId": "chart-2", "policy": {"method": "declining_balance", "annualRateBps": 2000}}
                ],
                "dimensions": {"region": "central"},
                "reason": "Reviewed useful life and residual now"
            })
        );
    }

    #[test]
    fn asset_decide_http_posts_and_rejects_before_transport() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"pol-1","status":"active","version":2},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_decision_key("approve", "0123456789abcdef0123456789abcdef")
            .expect("key");
        for outcome in [
            run(port.decide_asset_policy("pol-1", "approve", 1, "  ", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 1, "ab", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 0, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy(" ", "approve", 1, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy("pol-1", "post", 1, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 1, "Reviewed the policy now", "bad-key")),
        ] {
            assert!(matches!(outcome, Err(FinanceError::Invalid(_))));
        }
        assert_eq!(seen.lock().expect("lock").len(), 0);
        let decided = run(port.decide_asset_policy(
            "pol-1",
            "approve",
            1,
            "  Reviewed the policy now  ",
            &key,
        ))
        .expect("decided");
        assert_eq!(decided.status, "active");
        assert_eq!(decided.version, 2);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/asset-policies/pol-1/approve"));
        assert_eq!(
            calls[0].1,
            r#"{"expectedVersion":1,"reason":"Reviewed the policy now"}"#
        );
        assert_eq!(calls[0].2, key);
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"pol-1","status":"rejected","version":2},"context":{}}"#
                    .to_owned(),
                seen: seen2,
            },
        );
        assert!(matches!(
            run(wrong.decide_asset_policy(
                "pol-1",
                "approve",
                1,
                "Reviewed the policy now",
                &key
            ))
            .expect_err("wrong status"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn asset_run_http_posts_each_shape() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let run_input = AssetPolicyRunInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-05-31".to_owned(),
            depreciation_month: Some("2026-05".to_owned()),
            units: 250,
            usage_evidence: Some("Reviewed meter reading now".to_owned()),
            reason: "Monthly depreciation".to_owned(),
        };
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"run-9","status":"draft","version":1,"result":{"ordinal":6,"units":250,"books":[{"chartId":"chart-1","amount":"10.00","accumulated":"60.00","units":250}]}},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_run_prepare_key(nonce).expect("key");
        let prepared = run(port.prepare_asset_run("pol-1", &run_input, &key)).expect("run");
        assert_eq!(prepared.result.ordinal, 6);
        assert_eq!(prepared.result.books[0].amount, "10.00");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policies/pol-1/runs"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["depreciationMonth"], Value::String("2026-05".into()));
        assert_eq!(sent["units"], serde_json::json!(250));
        assert_eq!(sent["usageEvidence"], Value::String("Reviewed meter reading now".into()));
        drop(calls);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-9","status":"posted","version":2,"journalIds":["journal-9"]},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_run_decide_key("post", nonce).expect("key");
        let decided = run(port.decide_asset_run(
            "run-9",
            "post",
            1,
            "Reviewed the depreciation now",
            &key,
        ))
        .expect("posted");
        assert_eq!(decided.journal_ids, vec!["journal-9".to_owned()]);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policy-runs/run-9/post"));
        drop(calls);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-9","status":"reversed","version":3,"reversalJournalIds":["journal-10"]},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_reverse_key(nonce).expect("key");
        let input = AssetPolicyReversalInput {
            expected_version: 2,
            reason: "Correcting the monthly depreciation".to_owned(),
            period_id: "period-2".to_owned(),
            entry_date: "2026-06-15".to_owned(),
        };
        let reversed = run(port.reverse_asset_run("run-9", &input, &key)).expect("reversed");
        assert_eq!(reversed.reversal_journal_ids, vec!["journal-10".to_owned()]);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policy-runs/run-9/reverse"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 2,
                "reason": "Correcting the monthly depreciation",
                "periodId": "period-2",
                "entryDate": "2026-06-15"
            })
        );
    }

    #[test]
    fn asset_validation_keys_and_defaults() {
        let nonce = "0123456789abcdef0123456789abcdef";
        assert!(validate_asset_prepare(&asset_prepare_input()).is_ok());
        let mut bad = asset_prepare_input();
        bad.books[1].annual_rate_bps = Some(0);
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1].annual_rate_bps = Some(10_001);
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1] = AssetPolicyBookInput {
            total_units: Some(0),
            ..bad.books[1].clone()
        };
        bad.books[1].method = "units_of_production".to_owned();
        bad.books[1].annual_rate_bps = None;
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1].chart_id = "chart-1".to_owned();
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.expected_version = 0;
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.reason = "ab".to_owned();
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.effective_date = Some("2026-02-30".to_owned());
        assert!(validate_asset_prepare(&bad).is_err());
        let run_input = AssetPolicyRunInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-05-31".to_owned(),
            depreciation_month: Some("2026-13".to_owned()),
            units: 0,
            usage_evidence: None,
            reason: "Monthly depreciation".to_owned(),
        };
        assert!(validate_asset_run_prepare(&run_input).is_err());
        let mut run_input = run_input;
        run_input.depreciation_month = Some("2026-05".to_owned());
        run_input.usage_evidence = Some("ab".to_owned());
        assert!(validate_asset_run_prepare(&run_input).is_err());
        run_input.usage_evidence = None;
        assert!(validate_asset_run_prepare(&run_input).is_ok());
        assert!(valid_command_key(&asset_prepare_key(nonce).expect("key")));
        assert_ne!(
            asset_prepare_key(nonce).expect("key"),
            asset_decision_key("approve", nonce).expect("key")
        );
        assert_ne!(
            asset_run_decide_key("post", nonce).expect("key"),
            asset_run_decide_key("reject", nonce).expect("key")
        );
        assert_eq!(asset_decision_key("post", nonce), None);
        assert_eq!(asset_run_decide_key("approve", nonce), None);
        assert_eq!(asset_prepare_key("short"), None);
        assert!(matches!(
            run(SummaryOnly.get_asset_policy_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_asset_policy(
                &asset_prepare_input(),
                &asset_prepare_key(nonce).expect("key")
            ))
            .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_asset_policy(
                "pol-1",
                "approve",
                1,
                "Reviewed the policy now",
                &asset_decision_key("approve", nonce).expect("key")
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_asset_run(
                "pol-1",
                &run_input,
                &asset_run_prepare_key(nonce).expect("key")
            ))
            .expect_err("default run"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_asset_run(
                "run-1",
                "post",
                1,
                "Reviewed the depreciation now",
                &asset_run_decide_key("post", nonce).expect("key")
            ))
            .expect_err("default run decide"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.reverse_asset_run(
                "run-1",
                &AssetPolicyReversalInput {
                    expected_version: 2,
                    reason: "Correcting the monthly depreciation".to_owned(),
                    period_id: "period-2".to_owned(),
                    entry_date: "2026-06-15".to_owned(),
                },
                &asset_reverse_key(nonce).expect("key")
            ))
            .expect_err("default reverse"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn calc_validation_keys_and_defaults() {
        assert!(validate_calc_decision(1, "abc").is_ok());
        assert!(validate_calc_decision(0, "Reviewed now").is_err());
        assert!(validate_calc_decision(1, "ab").is_err());
        assert!(validate_calc_decision(1, &"x".repeat(1001)).is_err());
        assert_eq!(calc_action("bogus"), None);
        let review = calc_decision_key("review", "0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&review));
        assert_ne!(review, calc_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key"));
        assert_eq!(calc_decision_key("review", "short"), None);
        assert_eq!(calc_decision_key("post", "0123456789abcdef0123456789abcdef"), None);
        assert!(matches!(
            run(SummaryOnly.get_engine_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_calc_detail("run-1")).expect_err("default detail"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_calc("run-1", "review", 1, "Reviewed the allocation now", &review)).expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
    }
}
