use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::booking::date_days;
use erpx_client::wire::{
    command_key as wire_command_key, cursor_suffix, data_envelope, error_code, error_message,
    escape, public_headers, text_of, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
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
pub struct SupplierBatch {
    pub id: String,
    pub company_id: String,
    pub currency: String,
    pub bank_account_id: String,
    pub planned_date: String,
    pub status: String,
    pub version: i64,
    pub pending_count: i64,
    pub failed_count: i64,
    pub unknown_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupplierBatchPage {
    pub items: Vec<SupplierBatch>,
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
pub struct PaymentCreateInput {
    pub party_id: Option<String>,
    pub kind: String,
    pub payment_number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount: String,
    pub bank_account: Option<String>,
    pub settlement_invoice_id: Option<String>,
    pub correction_payment_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedPayment {
    pub id: String,
    pub amount: String,
    pub outstanding: String,
    pub status: String,
    pub version: i64,
    pub settlement_invoice_id: Option<String>,
    pub correction_payment_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpenseCreateInput {
    pub request_kind: String,
    pub person_id: Option<String>,
    pub expense_date: Option<String>,
    pub merchant: Option<String>,
    pub receipt_reference: Option<String>,
    pub business_purpose: String,
    pub currency: Option<String>,
    pub amount: String,
    pub tax: Option<String>,
    pub category_account_id: Option<String>,
    pub payee_party_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedExpense {
    pub id: String,
    pub status: String,
    pub stage: Option<String>,
    pub version: i64,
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
pub struct AccrualScheduleDetail {
    pub schedule: AccrualSchedule,
    pub runs: Vec<AccrualRun>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccrualScheduleDetailOutcome {
    Found(AccrualScheduleDetail),
    Missing,
    Denied,
    Duplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualRunDetail {
    pub run: AccrualRun,
    pub schedule: Option<AccrualSchedule>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccrualRunDetailOutcome {
    Found(AccrualRunDetail),
    Missing,
    Denied,
    Duplicate,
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
pub struct FixedAsset {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost_minor: i64,
    pub residual_minor: i64,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub activation_journal_id: Option<String>,
    pub status: String,
    pub created_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetPage {
    pub items: Vec<FixedAsset>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetEvent {
    pub id: String,
    pub event_type: String,
    pub asset_version: i64,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDepreciation {
    pub id: String,
    pub depreciation_month: String,
    pub amount_minor: i64,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDisposal {
    pub id: String,
    pub status: String,
    pub proceeds_minor: i64,
    pub proceeds_account_id: Option<String>,
    pub journal_id: Option<String>,
    pub entry_date: String,
    pub created_by: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDetail {
    pub asset: FixedAsset,
    pub events: Vec<FixedAssetEvent>,
    pub depreciations: Vec<FixedAssetDepreciation>,
    pub disposals: Vec<FixedAssetDisposal>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetCreateInput {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost: String,
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetEditInput {
    pub create: FixedAssetCreateInput,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetActivateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub offset_account_id: String,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDepreciateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDisposalInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds: String,
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepreciatedFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedFixedDisposal {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedFixedDisposal {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub asset_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentAccount {
    pub id: String,
    pub chart_id: String,
    pub chart_name: String,
    pub code: String,
    pub name: String,
    pub currency: Option<String>,
    pub category: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentBank {
    pub id: String,
    pub version: i64,
    pub amount_minor: i64,
    pub currency: String,
    pub transaction_date: String,
    pub external_id: String,
    pub bank_account: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentContent {
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub start_date: String,
    pub first_due_date: Option<String>,
    pub months: i64,
    pub annual_rate_bps: i64,
    pub payment: String,
    pub principal: Option<String>,
    pub bank_account_id: String,
    pub liability_account_id: String,
    pub interest_account_id: String,
    pub right_of_use_account_id: Option<String>,
    pub accumulated_account_id: Option<String>,
    pub depreciation_account_id: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentScheduleRow {
    pub ordinal: i64,
    pub due_date: String,
    pub payment: String,
    pub interest: String,
    pub principal: String,
    pub closing: String,
    pub depreciation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentSchedule {
    pub principal: String,
    pub rows: Vec<InstrumentScheduleRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentEdition {
    pub id: String,
    pub root_id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub edition: i64,
    pub version: i64,
    pub status: String,
    pub content: InstrumentContent,
    pub schedule: InstrumentSchedule,
    pub activation_journal_id: Option<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunResult {
    pub payment: String,
    pub interest: String,
    pub principal: String,
    pub closing: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRun {
    pub id: String,
    pub instrument_id: String,
    pub kind: String,
    pub ordinal: i64,
    pub version: i64,
    pub status: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
    pub result: InstrumentRunResult,
    pub journal_id: Option<String>,
    pub reversal_journal_id: Option<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentWorkspace {
    pub editions: Vec<InstrumentEdition>,
    pub runs: Vec<InstrumentRun>,
    pub accounts: Vec<InstrumentAccount>,
    pub periods: Vec<InstrumentPeriod>,
    pub bank: Vec<InstrumentBank>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentPrepareInput {
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub start_date: String,
    pub first_due_date: Option<String>,
    pub months: i64,
    pub annual_rate_bps: i64,
    pub payment: String,
    pub principal: Option<String>,
    pub bank_account_id: String,
    pub liability_account_id: String,
    pub interest_account_id: String,
    pub right_of_use_account_id: Option<String>,
    pub accumulated_account_id: Option<String>,
    pub depreciation_account_id: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
    pub period_id: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunPrepareInput {
    pub expected_version: i64,
    pub kind: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentReverseInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub principal: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedInstrumentRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: InstrumentRunResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxProfile {
    pub statutory_chart_id: String,
    pub effective_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCandidate {
    pub id: String,
    pub version: i64,
    pub document_number: String,
    pub document_date: String,
    pub kind: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub accounting_date: String,
    pub party_name: String,
    pub source_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEvidence {
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntry {
    pub id: String,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub direction: String,
    pub document_date: String,
    pub accounting_date: String,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub taxable_minor: i64,
    pub tax_minor: i64,
    pub deductible_minor: i64,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
    pub correction_id: Option<String>,
    pub replaces_entry_id: Option<String>,
    pub original_entry_id: Option<String>,
    pub evidence: TaxEvidence,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrection {
    pub id: String,
    pub root_entry_id: String,
    pub family_source_id: String,
    pub reason: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackage {
    pub id: String,
    pub filing_kind: String,
    pub filing_month: Option<String>,
    pub chart_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub approved_by: Option<String>,
    pub review_reason: Option<String>,
    pub filing_reference: Option<String>,
    pub export_hash: Option<String>,
    pub original_package_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxResultFacts {
    pub output_vat_minor: i64,
    pub input_vat_minor: i64,
    pub deductible_input_minor: i64,
    pub disallowed_input_minor: i64,
    pub net_minor: i64,
    pub payable_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxReconciliationRow {
    pub account_id: String,
    pub direction: String,
    pub code: String,
    pub name: String,
    pub ledger_minor: i64,
    pub register_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxReconciliation {
    pub rows: Vec<TaxReconciliationRow>,
    pub missing: i64,
    pub pending_corrections: i64,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxWorkspace {
    pub chart_id: String,
    pub filing_month: String,
    pub profiles: Vec<TaxProfile>,
    pub entries: Vec<TaxEntry>,
    pub candidates: Vec<TaxCandidate>,
    pub packages: Vec<TaxPackage>,
    pub corrections: Vec<TaxCorrection>,
    pub reconciliation: Option<TaxReconciliation>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialBalanceRow {
    pub code: String,
    pub name: String,
    pub category: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub balance_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportBalanceSheet {
    pub assets: String,
    pub liabilities: String,
    pub equity: String,
    pub recorded_equity: String,
    pub unclosed_profit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportProfitAndLoss {
    pub revenue: String,
    pub expenses: String,
    pub other_income: String,
    pub other_expenses: String,
    pub net_profit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialReport {
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub balance_sheet: ReportBalanceSheet,
    pub profit_and_loss: ReportProfitAndLoss,
    pub trial_balance: Vec<TrialBalanceRow>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayAmount {
    pub currency: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayAttention {
    pub id: String,
    pub label: String,
    pub description: String,
    pub count: i64,
    pub amount_minor: Option<i64>,
    pub currency: Option<String>,
    pub amounts: Vec<TodayAmount>,
    pub href: String,
    pub tone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Today {
    pub can_approve: bool,
    pub can_pay: bool,
    pub can_prepare: bool,
    pub currency: Option<String>,
    pub total_attention: i64,
    pub attention: Vec<TodayAttention>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayTeamItem {
    pub id: String,
    pub kind: String,
    pub queue: String,
    pub can_act: Option<bool>,
    pub action_kind: Option<String>,
    pub relationships: Vec<String>,
    pub updated_at: i64,
    pub source_id: Option<String>,
    pub href: String,
    pub category: Option<String>,
    pub setup_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodayTeam {
    pub items: Vec<TodayTeamItem>,
    pub unavailable_sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementPackage {
    pub id: String,
    pub start_date: String,
    pub end_date: String,
    pub comparative_start_date: String,
    pub comparative_end_date: String,
    pub edition: i64,
    pub previous_package_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryDetail {
    pub entry: TaxEntry,
    pub history: Vec<TaxEntry>,
    pub current_id: Option<String>,
    pub current_source_version: Option<i64>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionEntry {
    pub previous: TaxEntry,
    pub replacement: TaxEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionDetail {
    pub correction: TaxCorrection,
    pub entries: Vec<TaxCorrectionEntry>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackageEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackageDetail {
    pub package: TaxPackage,
    pub result: TaxResultFacts,
    pub register: Vec<TaxEntry>,
    pub events: Vec<TaxPackageEvent>,
    pub current_register_matches: bool,
    pub pending_corrections: i64,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxEntryPrepareInput {
    pub source_type: String,
    pub source_id: String,
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxCorrectionPrepareInput {
    pub expected_entry_version: i64,
    pub expected_source_version: i64,
    pub tax_point_date: String,
    pub claim_month: String,
    pub document_reference: String,
    pub treatment: String,
    pub deductible_bps: i64,
    pub legal_basis: String,
    pub tax_point_evidence: String,
    pub document_evidence: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxPackagePrepareInput {
    pub chart_id: String,
    pub filing_month: String,
    pub filing_kind: String,
    pub original_package_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxFilingInput {
    pub expected_version: i64,
    pub reason: String,
    pub filing_reference: String,
    pub filed_date: String,
    pub receipt_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxEntry {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub tax_minor: i64,
    pub deductible_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedTax {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxCorrection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub entry_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTaxPackage {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: TaxResultFacts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedTaxPackage {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub filename: String,
    pub content: String,
    pub export_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionInvoice {
    pub id: String,
    pub invoice_number: String,
    pub due_date: String,
    pub currency: String,
    pub outstanding_minor: i64,
    pub version: i64,
    pub party_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionCase {
    pub id: String,
    pub invoice_id: String,
    pub invoice_version: i64,
    pub current_invoice_version: i64,
    pub as_of_date: String,
    pub stage: String,
    pub amount_minor: i64,
    pub currency: String,
    pub message: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
    pub parent_case_id: Option<String>,
    pub revision_number: Option<i64>,
    pub revision_reason: Option<String>,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPage {
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionWorkspace {
    pub as_of: String,
    pub invoices: Vec<CollectionInvoice>,
    pub cases: Vec<CollectionCase>,
    pub invoice_page: CollectionPage,
    pub case_page: CollectionPage,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashForecastMonth {
    pub month: String,
    pub movement: String,
    pub closing: String,
    pub invoice_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashForecast {
    pub chart_id: String,
    pub as_of: String,
    pub currency: String,
    pub opening: String,
    pub basis: String,
    pub months: Vec<CashForecastMonth>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionPrepareInput {
    pub invoice_id: String,
    pub expected_version: i64,
    pub as_of: String,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionReviseInput {
    pub expected_version: i64,
    pub expected_invoice_version: i64,
    pub as_of: String,
    pub message: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedCollection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub message: String,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevisedCollection {
    pub id: String,
    pub root_id: String,
    pub parent_id: String,
    pub revision: i64,
    pub version: i64,
    pub status: String,
    pub message: String,
    pub stage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedCollection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub adapter: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvMapping {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAutomationTxn {
    pub id: String,
    pub external_id: String,
    pub description: String,
    pub transaction_date: String,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCashLine {
    pub id: String,
    pub description: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub journal_id: String,
    pub journal_number: String,
    pub currency: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchSuggestion {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub confidence: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupBank {
    pub id: String,
    pub external_id: String,
    pub transaction_date: String,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupLine {
    pub id: String,
    pub journal_id: String,
    pub entry_date: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroup {
    pub id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub proposed_by: String,
    pub reason: Option<String>,
    pub banks: Vec<BankMatchGroupBank>,
    pub lines: Vec<BankMatchGroupLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAutomationWorkspace {
    pub mappings: Vec<BankCsvMapping>,
    pub groups: Vec<BankMatchGroup>,
    pub suggestions: Vec<BankMatchSuggestion>,
    pub rows: Vec<BankAutomationTxn>,
    pub targets: Vec<BankCashLine>,
    pub suggestion_targets: Vec<BankCashLine>,
    pub bank_page: CollectionPage,
    pub cash_page: CollectionPage,
    pub group_page: CollectionPage,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvMappingInput {
    pub name: String,
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: Option<String>,
    pub date_format: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedBankCsvMapping {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankCsvImportInput {
    pub mapping_id: String,
    pub bank_account_id: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub csv: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBankCsv {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub rows: i64,
    pub imported: i64,
    pub opening_minor: i64,
    pub closing_minor: i64,
    pub file_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankMatchGroupInput {
    pub bank_transaction_ids: Vec<String>,
    pub journal_line_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedBankMatchGroup {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBankMatchGroup {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessContract {
    pub id: String,
    pub root_id: String,
    pub parent_id: Option<String>,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub party_id: String,
    pub start_date: String,
    pub end_date: String,
    pub edition: i64,
    pub version: i64,
    pub status: String,
    pub content_json: String,
    pub currency: String,
    pub cycle: String,
    pub source_hash: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessBill {
    pub id: String,
    pub contract_id: String,
    pub root_id: String,
    pub contract_version: i64,
    pub billing_key: String,
    pub service_from: String,
    pub service_to: String,
    pub invoice_id: Option<String>,
    pub invoice_number: Option<String>,
    pub invoice_status: Option<String>,
    pub current_invoice_version: Option<i64>,
    pub source_hash: String,
    pub subtotal: String,
    pub tax: String,
    pub total: String,
    pub is_current: bool,
    pub parent_run_id: Option<String>,
    pub bill_edition: i64,
    pub revision_reason: Option<String>,
    pub version: i64,
    pub created_by: String,
    pub no_charge_status: Option<String>,
    pub prior_month: Option<String>,
    pub prior_invoice_date: String,
    pub prior_due_date: String,
    pub prior_usage_units: i64,
    pub prior_usage_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessRecognition {
    pub id: String,
    pub billing_run_id: String,
    pub item_key: String,
    pub due_date: String,
    pub entry_date: String,
    pub period_id: String,
    pub amount_minor: i64,
    pub account_id: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractAccount {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub control_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractParty {
    pub id: String,
    pub name: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractChart {
    pub id: String,
    pub name: String,
    pub base_currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractCorrection {
    pub id: String,
    pub billing_run_id: Option<String>,
    pub number: String,
    pub entry_date: String,
    pub period_id: String,
    pub status: String,
    pub version: i64,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
    pub review_reason: Option<String>,
    pub credit_journal_id: Option<String>,
    pub replacement_bill_id: Option<String>,
    pub credited_minor: Option<i64>,
    pub refund_minor: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessContractWorkspace {
    pub contracts: Vec<BusinessContract>,
    pub bills: Vec<BusinessBill>,
    pub recognitions: Vec<BusinessRecognition>,
    pub accounts: Vec<ContractAccount>,
    pub parties: Vec<ContractParty>,
    pub charts: Vec<ContractChart>,
    pub periods: Vec<ContractPeriod>,
    pub corrections: Vec<ContractCorrection>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractTierInput {
    pub up_to: Option<i64>,
    pub unit_price: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractPricing {
    pub kind: String,
    pub amount: Option<String>,
    pub tiers: Vec<ContractTierInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractMilestoneInput {
    pub date: String,
    pub weight: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractObligationInput {
    pub key: String,
    pub name: String,
    pub standalone_price: String,
    pub revenue_account_id: String,
    pub mode: String,
    pub milestones: Vec<ContractMilestoneInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessContractPrepareInput {
    pub chart_id: String,
    pub party_id: String,
    pub number: String,
    pub name: String,
    pub currency: String,
    pub start_date: String,
    pub end_date: String,
    pub parent_id: Option<String>,
    pub expected_version: Option<i64>,
    pub reason: String,
    pub cycle: String,
    pub pricing: ContractPricing,
    pub receivable_account_id: String,
    pub deferred_account_id: String,
    pub tax_bps: i64,
    pub tax_code: Option<String>,
    pub tax_account_id: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub obligations: Vec<ContractObligationInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessBillInput {
    pub expected_version: i64,
    pub month: Option<String>,
    pub invoice_date: String,
    pub due_date: String,
    pub usage_units: i64,
    pub usage_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBusinessContract {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub edition: i64,
    pub source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBusinessContract {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBusinessBill {
    pub id: String,
    pub invoice_id: Option<String>,
    pub source_hash: String,
    pub status: String,
    pub service_from: String,
    pub service_to: String,
    pub subtotal: String,
    pub tax: String,
    pub total: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesInvoiceRow {
    pub id: String,
    pub number: String,
    pub party_id: String,
    pub party_name: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub outstanding_minor: i64,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesMoneyRow {
    pub currency: String,
    pub awaiting_minor: Option<i64>,
    pub overdue_minor: Option<i64>,
    pub received_minor: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SalesListFilters {
    pub q: Option<String>,
    pub status: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub currency: Option<String>,
    pub queue: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesInvoiceListData {
    pub items: Vec<SalesInvoiceRow>,
    pub summary: Vec<SalesMoneyRow>,
    pub received: Vec<SalesMoneyRow>,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
    pub has_more: bool,
    pub permission_required: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesInvoiceLineInput {
    pub description: String,
    pub quantity: String,
    pub unit_price: String,
    pub tax_bps: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesInvoiceCreateInput {
    pub party_id: String,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub completion_confirmed: bool,
    pub completion_note: String,
    pub lines: Vec<SalesInvoiceLineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatedSalesInvoice {
    pub id: String,
    pub number: String,
    pub total: String,
    pub outstanding: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesChartRef {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesAccountRef {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub status: String,
    pub control_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesPartyRef {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsEdition {
    pub id: String,
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub status: String,
    pub version: i64,
    pub reason: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub review_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsIssue {
    pub currency: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsWorkspaceData {
    pub editions: Vec<SalesDefaultsEdition>,
    pub charts: Vec<SalesChartRef>,
    pub accounts: Vec<SalesAccountRef>,
    pub parties: Vec<SalesPartyRef>,
    pub usable_defaults: Vec<String>,
    pub issues: Vec<SalesDefaultsIssue>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsPrepareInput {
    pub chart_id: String,
    pub currency: String,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsDecideInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesDefaultsOutcome {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesReceiptAllocation {
    pub invoice_id: String,
    pub invoice_number: String,
    pub amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesReceiptDetail {
    pub id: String,
    pub payment_id: String,
    pub document_number: String,
    pub receipt_date: String,
    pub currency: String,
    pub amount_minor: i64,
    pub issued_by: String,
    pub payment_version: i64,
    pub sha256: String,
    pub status: String,
    pub company_name: String,
    pub customer_name: String,
    pub customer_code: String,
    pub snapshot_date: String,
    pub bank_reference: String,
    pub journal_id: String,
    pub allocations: Vec<SalesReceiptAllocation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesReceiptExportData {
    pub content: String,
    pub sha256: String,
    pub document_number: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuedSalesReceipt {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessBillingFields {
    pub month: Option<String>,
    pub invoice_date: String,
    pub due_date: String,
    pub usage_units: i64,
    pub usage_evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessBillRevisionInput {
    pub expected_version: i64,
    pub invoice_expected_version: Option<i64>,
    pub billing: BusinessBillingFields,
    pub pricing: Option<ContractPricing>,
    pub obligations: Option<Vec<ContractObligationInput>>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessBillCorrectionInput {
    pub expected_version: i64,
    pub invoice_expected_version: i64,
    pub billing: BusinessBillingFields,
    pub pricing: Option<ContractPricing>,
    pub obligations: Option<Vec<ContractObligationInput>>,
    pub reason: String,
    pub number: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBillingCorrection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub credit_total: String,
    pub source_hash: String,
    pub subtotal: String,
    pub tax: String,
    pub total: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBillingCorrection {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub credit_journal_id: Option<String>,
    pub replacement_bill_id: Option<String>,
    pub credited_minor: Option<i64>,
    pub refund_minor: Option<i64>,
    pub refund_id: Option<String>,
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
    fn expense_access<'a>(&'a self) -> Fut<'a, Access> {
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
    fn list_supplier_batches<'a>(&'a self) -> Fut<'a, SupplierBatchPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "supplier batch list is not available on this connection".into(),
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
    fn create_payment<'a>(
        &'a self,
        input: &'a PaymentCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedPayment> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "payment create is not available on this connection".into(),
            ))
        })
    }
    fn create_expense<'a>(
        &'a self,
        input: &'a ExpenseCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedExpense> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "expense create is not available on this connection".into(),
            ))
        })
    }
    fn list_fixed_assets<'a>(&'a self) -> Fut<'a, FixedAssetPage> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset list is not available on this connection".into(),
            ))
        })
    }
    fn get_fixed_asset_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<FixedAssetDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset detail is not available on this connection".into(),
            ))
        })
    }
    fn create_fixed_asset<'a>(
        &'a self,
        input: &'a FixedAssetCreateInput,
        key: &'a str,
    ) -> Fut<'a, WrittenFixedAsset> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset create is not available on this connection".into(),
            ))
        })
    }
    fn edit_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetEditInput,
        key: &'a str,
    ) -> Fut<'a, WrittenFixedAsset> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset edit is not available on this connection".into(),
            ))
        })
    }
    fn cancel_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedAsset> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset cancel is not available on this connection".into(),
            ))
        })
    }
    fn activate_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetActivateInput,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedAsset> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset activation is not available on this connection".into(),
            ))
        })
    }
    fn depreciate_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetDepreciateInput,
        key: &'a str,
    ) -> Fut<'a, DepreciatedFixedAsset> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset depreciation is not available on this connection".into(),
            ))
        })
    }
    fn prepare_fixed_disposal<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetDisposalInput,
        key: &'a str,
    ) -> Fut<'a, PreparedFixedDisposal> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset disposal preparation is not available on this connection".into(),
            ))
        })
    }
    fn decide_fixed_disposal<'a>(
        &'a self,
        id: &'a str,
        post: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedDisposal> {
        let _ = (id, post, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "fixed asset disposal decision is not available on this connection".into(),
            ))
        })
    }
    fn get_instrument_workspace<'a>(&'a self) -> Fut<'a, InstrumentWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_instrument<'a>(
        &'a self,
        input: &'a InstrumentPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedInstrument> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_instrument<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedInstrument> {
        let _ = (id, approve, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument decision is not available on this connection".into(),
            ))
        })
    }
    fn prepare_instrument_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a InstrumentRunPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedInstrumentRun> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument payment prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_instrument_run<'a>(
        &'a self,
        id: &'a str,
        post: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedInstrument> {
        let _ = (id, post, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument payment decision is not available on this connection".into(),
            ))
        })
    }
    fn reverse_instrument_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a InstrumentReverseInput,
        key: &'a str,
    ) -> Fut<'a, ReversedInstrument> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "instrument payment reversal is not available on this connection".into(),
            ))
        })
    }
    fn get_tax_workspace<'a>(
        &'a self,
        chart_id: Option<&'a str>,
        filing_month: Option<&'a str>,
    ) -> Fut<'a, TaxWorkspace> {
        let _ = (chart_id, filing_month);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax register is not available on this connection".into(),
            ))
        })
    }
    fn get_tax_entry_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxEntryDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax entry detail is not available on this connection".into(),
            ))
        })
    }
    fn get_tax_correction_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxCorrectionDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax correction detail is not available on this connection".into(),
            ))
        })
    }
    fn get_tax_package_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxPackageDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package detail is not available on this connection".into(),
            ))
        })
    }
    fn get_financial_report<'a>(
        &'a self,
        chart_id: Option<&'a str>,
        period_id: Option<&'a str>,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
    ) -> Fut<'a, FinancialReport> {
        let _ = (chart_id, period_id, start_date, end_date);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "financial report is not available on this connection".into(),
            ))
        })
    }
    fn get_today<'a>(&'a self) -> Fut<'a, Today> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "today is not available on this connection".into(),
            ))
        })
    }
    fn get_today_team<'a>(&'a self) -> Fut<'a, TodayTeam> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "today team is not available on this connection".into(),
            ))
        })
    }
    fn list_statement_packages<'a>(
        &'a self,
        chart_id: &'a str,
    ) -> Fut<'a, Vec<StatementPackage>> {
        let _ = chart_id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "statement packages are not available on this connection".into(),
            ))
        })
    }
    fn prepare_tax_entry<'a>(
        &'a self,
        input: &'a TaxEntryPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxEntry> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax entry prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_tax_entry<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        let _ = (id, approve, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax entry review is not available on this connection".into(),
            ))
        })
    }
    fn prepare_tax_correction<'a>(
        &'a self,
        entry_id: &'a str,
        input: &'a TaxCorrectionPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxCorrection> {
        let _ = (entry_id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax correction prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_tax_correction<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxCorrection> {
        let _ = (id, approve, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax correction review is not available on this connection".into(),
            ))
        })
    }
    fn prepare_tax_package<'a>(
        &'a self,
        input: &'a TaxPackagePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxPackage> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package prepare is not available on this connection".into(),
            ))
        })
    }
    fn approve_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package approval is not available on this connection".into(),
            ))
        })
    }
    fn export_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ExportedTaxPackage> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package export is not available on this connection".into(),
            ))
        })
    }
    fn supersede_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        let _ = (id, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package supersede is not available on this connection".into(),
            ))
        })
    }
    fn file_tax_package<'a>(
        &'a self,
        id: &'a str,
        input: &'a TaxFilingInput,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "tax package filing is not available on this connection".into(),
            ))
        })
    }
    fn get_collection_workspace<'a>(
        &'a self,
        as_of: Option<&'a str>,
        invoice_cursor: Option<&'a str>,
        case_cursor: Option<&'a str>,
    ) -> Fut<'a, CollectionWorkspace> {
        let _ = (as_of, invoice_cursor, case_cursor);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "collection workspace is not available on this connection".into(),
            ))
        })
    }
    fn get_cash_forecast<'a>(
        &'a self,
        chart_id: &'a str,
        as_of: Option<&'a str>,
    ) -> Fut<'a, CashForecast> {
        let _ = (chart_id, as_of);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "cash forecast is not available on this connection".into(),
            ))
        })
    }
    fn prepare_collection<'a>(
        &'a self,
        input: &'a CollectionPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedCollection> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "collection prepare is not available on this connection".into(),
            ))
        })
    }
    fn revise_collection<'a>(
        &'a self,
        id: &'a str,
        input: &'a CollectionReviseInput,
        key: &'a str,
    ) -> Fut<'a, RevisedCollection> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "collection revise is not available on this connection".into(),
            ))
        })
    }
    fn decide_collection<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedCollection> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "collection decision is not available on this connection".into(),
            ))
        })
    }
    fn get_bank_automation_workspace<'a>(
        &'a self,
        chart: Option<&'a str>,
        q: Option<&'a str>,
        cash_query: Option<&'a str>,
        bank_cursor: Option<&'a str>,
        cash_cursor: Option<&'a str>,
        group_cursor: Option<&'a str>,
    ) -> Fut<'a, BankAutomationWorkspace> {
        let _ = (chart, q, cash_query, bank_cursor, cash_cursor, group_cursor);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank automation workspace is not available on this connection".into(),
            ))
        })
    }
    fn create_bank_csv_mapping<'a>(
        &'a self,
        input: &'a BankCsvMappingInput,
        key: &'a str,
    ) -> Fut<'a, CreatedBankCsvMapping> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank CSV mapping create is not available on this connection".into(),
            ))
        })
    }
    fn import_bank_csv<'a>(
        &'a self,
        input: &'a BankCsvImportInput,
        key: &'a str,
    ) -> Fut<'a, ImportedBankCsv> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank CSV import is not available on this connection".into(),
            ))
        })
    }
    fn propose_bank_match_group<'a>(
        &'a self,
        input: &'a BankMatchGroupInput,
        key: &'a str,
    ) -> Fut<'a, ProposedBankMatchGroup> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank match proposal is not available on this connection".into(),
            ))
        })
    }
    fn decide_bank_match_group<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBankMatchGroup> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "bank match decision is not available on this connection".into(),
            ))
        })
    }
    fn get_business_contract_workspace<'a>(
        &'a self,
    ) -> Fut<'a, BusinessContractWorkspace> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business contract workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_business_contract<'a>(
        &'a self,
        input: &'a BusinessContractPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessContract> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business contract prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_business_contract<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBusinessContract> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business contract decision is not available on this connection".into(),
            ))
        })
    }
    fn bill_business_contract<'a>(
        &'a self,
        id: &'a str,
        input: &'a BusinessBillInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessBill> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business contract billing is not available on this connection".into(),
            ))
        })
    }
    fn get_sales_invoice_list<'a>(
        &'a self,
        filters: &'a SalesListFilters,
    ) -> Fut<'a, SalesInvoiceListData> {
        let _ = filters;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales invoice list is not available on this connection".into(),
            ))
        })
    }
    fn create_sales_invoice<'a>(
        &'a self,
        input: &'a SalesInvoiceCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedSalesInvoice> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales invoice create is not available on this connection".into(),
            ))
        })
    }
    fn get_sales_defaults_workspace<'a>(
        &'a self,
    ) -> Fut<'a, SalesDefaultsWorkspaceData> {
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales defaults workspace is not available on this connection".into(),
            ))
        })
    }
    fn prepare_sales_defaults<'a>(
        &'a self,
        input: &'a SalesDefaultsPrepareInput,
        key: &'a str,
    ) -> Fut<'a, SalesDefaultsOutcome> {
        let _ = (input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales defaults prepare is not available on this connection".into(),
            ))
        })
    }
    fn decide_sales_defaults<'a>(
        &'a self,
        id: &'a str,
        input: &'a SalesDefaultsDecideInput,
        key: &'a str,
    ) -> Fut<'a, SalesDefaultsOutcome> {
        let _ = (id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales defaults decision is not available on this connection".into(),
            ))
        })
    }
    fn get_sales_receipt<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SalesReceiptDetail>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales receipt is not available on this connection".into(),
            ))
        })
    }
    fn export_sales_receipt<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<SalesReceiptExportData>> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales receipt export is not available on this connection".into(),
            ))
        })
    }
    fn issue_sales_receipt<'a>(
        &'a self,
        payment_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, IssuedSalesReceipt> {
        let _ = (payment_id, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "sales receipt issue is not available on this connection".into(),
            ))
        })
    }
    fn prepare_business_bill_revision<'a>(
        &'a self,
        bill_id: &'a str,
        input: &'a BusinessBillRevisionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessBill> {
        let _ = (bill_id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business bill revision is not available on this connection".into(),
            ))
        })
    }
    fn prepare_business_bill_correction<'a>(
        &'a self,
        bill_id: &'a str,
        input: &'a BusinessBillCorrectionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBillingCorrection> {
        let _ = (bill_id, input, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "business bill correction is not available on this connection".into(),
            ))
        })
    }
    fn decide_business_bill_correction<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBillingCorrection> {
        let _ = (id, action, expected_version, reason, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "billing correction decision is not available on this connection".into(),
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
    fn get_accrual_schedule_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, AccrualScheduleDetailOutcome> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual schedule detail is not available on this connection".into(),
            ))
        })
    }
    fn get_accrual_run_detail<'a>(&'a self, id: &'a str) -> Fut<'a, AccrualRunDetailOutcome> {
        let _ = id;
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "accrual run detail is not available on this connection".into(),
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

const STALE_SCOPE: &str =
    "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing";

const CTX_HEADERS: [&str; 9] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
];

pub struct HttpFinancePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: std::sync::Arc<std::sync::Mutex<Option<Context>>>,
    context_user: Option<String>,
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
            context: std::sync::Arc::new(std::sync::Mutex::new(None)),
            context_user: None,
            transport,
            seen: std::sync::Mutex::new(Access::none()),
        }
    }

    pub fn with_context(self, context: Context) -> Self {
        self.set_context(Some(context));
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user =
            (!user_id.is_empty()
                && user_id.len() <= 256
                && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
            .then_some(user_id);
        self
    }

    pub fn set_context(&self, context: Option<Context>) {
        let changed = match self.context.lock() {
            Ok(mut held) => {
                let changed = *held != context;
                *held = context;
                changed
            }
            Err(poisoned) => {
                let mut held = poisoned.into_inner();
                let changed = *held != context;
                *held = context;
                changed
            }
        };
        if changed {
            if let Ok(mut slot) = self.seen.lock() {
                *slot = Access::none();
            }
        }
    }

    pub fn shared_context(&self) -> std::sync::Arc<std::sync::Mutex<Option<Context>>> {
        self.context.clone()
    }

    pub fn with_shared_context(
        mut self,
        context: std::sync::Arc<std::sync::Mutex<Option<Context>>>,
    ) -> Self {
        self.context = context;
        self
    }

    fn held_context(&self) -> Option<Context> {
        match self.context.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn stamp_and_headers(&self) -> (String, Vec<(String, String)>) {
        let held = self.held_context();
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let mut blocked: Vec<&str> = CTX_HEADERS.to_vec();
        blocked.push("x-erpx-context-user");
        let mut out = public_headers(&self.headers, &blocked);
        if let Some(context) = &held {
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
            if let Some(module) = context.module() {
                out.push((CTX_HEADERS[6].to_owned(), module.to_owned()));
            }
            if let Some(destination) = context.destination() {
                out.push((CTX_HEADERS[7].to_owned(), destination.to_owned()));
            }
            if let Some(proof) = context.proof() {
                out.push((CTX_HEADERS[8].to_owned(), proof.to_owned()));
            }
            if let Some(user_id) = &self.context_user {
                out.push(("x-erpx-context-user".to_owned(), user_id.clone()));
            }
        }
        (stamp, out)
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        self.stamp_and_headers().1
    }

    fn stamp_live(&self, stamp: &str) -> bool {
        ContextIdentity::stamp_with_user(&self.held_context(), self.context_user.as_deref())
            == stamp
    }

    fn expense_context_ready(&self) -> bool {
        self.context_user.is_some() && self.held_context().is_some()
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/finance{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn expenses_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/expenses{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn work_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/work{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get_work(&self, suffix: &str) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let (stamp, headers) = self.stamp_and_headers();
        let reply = match self.transport.get(&self.work_url(suffix), &headers) {
            Ok(reply) => reply,
            Err(message) => {
                return Err(if self.stamp_live(&stamp) {
                    FetchError::Transport(message).into_error()
                } else {
                    FinanceError::Unavailable(STALE_SCOPE.into())
                });
            }
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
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

    fn get_expenses(&self, suffix: &str) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let (stamp, headers) = self.stamp_and_headers();
        let reply = match self.transport.get(&self.expenses_url(suffix), &headers) {
            Ok(reply) => reply,
            Err(message) => {
                return Err(if self.stamp_live(&stamp) {
                    FetchError::Transport(message).into_error()
                } else {
                    FinanceError::Unavailable(STALE_SCOPE.into())
                });
            }
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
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

    fn post_expenses(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, FinanceError> {
        if self.slug.is_empty() {
            return Err(FinanceError::Invalid("holding slug is required".into()));
        }
        let (stamp, mut headers) = self.stamp_and_headers();
        headers.extend(
            extra
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-record"))
                .cloned(),
        );
        let reply = match self.transport.post(&self.expenses_url(suffix), &headers, body) {
            Ok(reply) => reply,
            Err(message) => {
                return Err(if self.stamp_live(&stamp) {
                    FetchError::Transport(message).into_error()
                } else {
                    FinanceError::Unavailable(STALE_SCOPE.into())
                });
            }
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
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

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let (stamp, headers) = self.stamp_and_headers();
        let reply = match self.transport.get(&self.url(suffix), &headers) {
            Ok(reply) => reply,
            Err(message) => {
                return Err(if self.stamp_live(&stamp) {
                    FetchError::Transport(message)
                } else {
                    FetchError::Stale
                });
            }
        };
        if !self.stamp_live(&stamp) {
            return Err(FetchError::Stale);
        }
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
        let (stamp, mut headers) = self.stamp_and_headers();
        headers.extend(
            extra
                .iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-record"))
                .cloned(),
        );
        let reply = match self.transport.post(&self.url(suffix), &headers, body) {
            Ok(reply) => reply,
            Err(message) => {
                return Err(if self.stamp_live(&stamp) {
                    FetchError::Transport(message).into_error()
                } else {
                    FinanceError::Unavailable(STALE_SCOPE.into())
                });
            }
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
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

    fn supplier_batch_page(&self) -> Result<SupplierBatchPage, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get("/supplier-batches")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing supplier batch list".into()))?;
        let items = supplier_batches_of(rows, company.as_deref())?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        Ok(SupplierBatchPage {
            items,
            access: supplier_batch_access_of_body(&reply.body),
        })
    }

    fn expense_access_data(&self) -> Result<Access, FinanceError> {
        if !self.expense_context_ready() {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get_expenses("")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        expense_access_of_body(&reply.body, company.as_deref())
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

    fn create_payment_record(
        &self,
        input: &PaymentCreateInput,
        key: &str,
    ) -> Result<CreatedPayment, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = payment_create_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/payments", &body, &extra)?;
        created_payment_of(&data_of(&reply.body)?)
    }

    fn create_expense_record(
        &self,
        input: &ExpenseCreateInput,
        key: &str,
    ) -> Result<CreatedExpense, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = expense_create_body(input).map_err(FinanceError::Invalid)?;
        if !self.expense_context_ready() {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = match self.post_expenses("", &body, &extra) {
            Ok(reply) => reply,
            Err(FinanceError::Unavailable(message)) => {
                return Err(FinanceError::Unavailable(format!(
                    "{message}; expense create outcome unknown; retry with the same idempotency key"
                )));
            }
            Err(error) => return Err(error),
        };
        created_expense_of(&data_of(&reply.body)?)
    }

    fn fixed_asset_page(&self) -> Result<FixedAssetPage, FinanceError> {
        let reply = self.get("/assets")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing fixed asset list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                fixed_asset_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed fixed asset row".into()))
            })
            .collect::<Result<Vec<FixedAsset>, FinanceError>>()?;
        Ok(FixedAssetPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    fn fixed_asset_detail(
        &self,
        id: &str,
    ) -> Result<Option<FixedAssetDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let suffix = format!("/assets/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let malformed = || FinanceError::Unavailable("malformed fixed asset detail".into());
        let asset_row = data
            .get("asset")
            .ok_or_else(malformed)?;
        let asset = fixed_asset_of(asset_row).ok_or_else(malformed)?;
        if asset.id != id {
            return Err(malformed());
        }
        let events = fixed_asset_events_of(&data).ok_or_else(malformed)?;
        let depreciations = fixed_asset_depreciations_of(&data).ok_or_else(malformed)?;
        let disposals = fixed_asset_disposals_of(&data).ok_or_else(malformed)?;
        Ok(Some(FixedAssetDetail {
            asset,
            events,
            depreciations,
            disposals,
            access: access_of_body(&reply.body).unwrap_or_default(),
            viewer_id: context_user_id(&reply.body),
        }))
    }

    fn fixed_asset_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        self.post(suffix, body, &extra)
    }

    fn create_fixed_asset_record(
        &self,
        input: &FixedAssetCreateInput,
        key: &str,
    ) -> Result<WrittenFixedAsset, FinanceError> {
        let body = fixed_asset_create_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.fixed_asset_post("/assets", &body, key)?;
        written_fixed_asset_of(&data_of(&reply.body)?, true, 0)
    }

    fn edit_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetEditInput,
        key: &str,
    ) -> Result<WrittenFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_edit_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/edit", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        written_fixed_asset_of(&data_of(&reply.body)?, false, input.expected_version)
            .and_then(|written| {
                if written.id == id {
                    Ok(written)
                } else {
                    Err(FinanceError::Unavailable(
                        "malformed fixed asset edit".into(),
                    ))
                }
            })
    }

    fn cancel_fixed_asset_record(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/cancel", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_asset_of(&data_of(&reply.body)?, id, expected_version, "retired", false)
    }

    fn activate_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetActivateInput,
        key: &str,
    ) -> Result<DecidedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_activate_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/activate", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_asset_of(
            &data_of(&reply.body)?,
            id,
            input.expected_version,
            "in_service",
            true,
        )
    }

    fn depreciate_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetDepreciateInput,
        key: &str,
    ) -> Result<DepreciatedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_depreciate_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/depreciate", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        depreciated_fixed_asset_of(&data_of(&reply.body)?, id, input.expected_version)
    }

    fn prepare_fixed_disposal_record(
        &self,
        id: &str,
        input: &FixedAssetDisposalInput,
        key: &str,
    ) -> Result<PreparedFixedDisposal, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_disposal_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/disposals", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        prepared_fixed_disposal_of(&data_of(&reply.body)?, id)
    }

    fn decide_fixed_disposal_record(
        &self,
        id: &str,
        post: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedFixedDisposal, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed disposal id is required".into()));
        }
        let body = fixed_asset_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/asset-disposals/{}/{}",
            escape(id),
            if post { "post" } else { "cancel" }
        );
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_disposal_of(&data_of(&reply.body)?, id, expected_version, post)
    }

    fn instrument_workspace_data(&self) -> Result<InstrumentWorkspace, FinanceError> {
        let reply = self.get("/instruments")?;
        let data = data_of(&reply.body)?;
        instrument_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn instrument_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        self.post(suffix, body, &extra)
    }

    fn prepare_instrument_record(
        &self,
        input: &InstrumentPrepareInput,
        key: &str,
    ) -> Result<PreparedInstrument, FinanceError> {
        let body = instrument_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.instrument_post("/instruments", &body, key)?;
        prepared_instrument_of(&data_of(&reply.body)?)
    }

    fn decide_instrument_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument id is required".into()));
        }
        let body = instrument_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/instruments/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.instrument_post(&suffix, &body, key)?;
        decided_instrument_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if approve { "active" } else { "rejected" },
            approve,
        )
    }

    fn prepare_instrument_run_record(
        &self,
        id: &str,
        input: &InstrumentRunPrepareInput,
        key: &str,
    ) -> Result<PreparedInstrumentRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument id is required".into()));
        }
        let body = instrument_run_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/instruments/{}/runs", escape(id));
        let reply = self.instrument_post(&suffix, &body, key)?;
        prepared_instrument_run_of(&data_of(&reply.body)?)
    }

    fn decide_instrument_run_record(
        &self,
        id: &str,
        post: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument payment id is required".into()));
        }
        let body = instrument_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/instrument-runs/{}/{}",
            escape(id),
            if post { "post" } else { "reject" }
        );
        let reply = self.instrument_post(&suffix, &body, key)?;
        decided_instrument_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if post { "posted" } else { "rejected" },
            post,
        )
    }

    fn reverse_instrument_run_record(
        &self,
        id: &str,
        input: &InstrumentReverseInput,
        key: &str,
    ) -> Result<ReversedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument payment id is required".into()));
        }
        let body = instrument_reverse_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/instrument-runs/{}/reverse", escape(id));
        let reply = self.instrument_post(&suffix, &body, key)?;
        reversed_instrument_of(&data_of(&reply.body)?, id, input.expected_version)
    }

    fn financial_report_data(
        &self,
        chart_id: Option<&str>,
        period_id: Option<&str>,
        start_date: Option<&str>,
        end_date: Option<&str>,
    ) -> Result<FinancialReport, FinanceError> {
        let mut suffix = "/reports".to_owned();
        let mut query: Vec<String> = Vec::new();
        if let Some(chart_id) = chart_id.filter(|value| !value.trim().is_empty()) {
            query.push(format!("chart={}", escape(chart_id)));
        }
        if let Some(period_id) = period_id.filter(|value| !value.trim().is_empty()) {
            query.push(format!("periodId={}", escape(period_id)));
        }
        if let Some(start_date) = start_date.filter(|value| !value.trim().is_empty()) {
            query.push(format!("startDate={}", escape(start_date)));
        }
        if let Some(end_date) = end_date.filter(|value| !value.trim().is_empty()) {
            query.push(format!("endDate={}", escape(end_date)));
        }
        if !query.is_empty() {
            suffix.push('?');
            suffix.push_str(&query.join("&"));
        }
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        financial_report_of(&data, access_of_body(&reply.body).unwrap_or_default())
    }

    fn today_data(&self) -> Result<Today, FinanceError> {
        let reply = self.get("/today")?;
        let data = data_of(&reply.body)?;
        today_of(&data)
    }

    fn today_team_data(&self) -> Result<TodayTeam, FinanceError> {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let reply = self.get_work("/native-snapshot")?;
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        today_team_of(&reply.body, company.as_deref())
    }

    fn statement_packages_data(
        &self,
        chart_id: &str,
    ) -> Result<Vec<StatementPackage>, FinanceError> {
        let chart_id = chart_id.trim();
        if chart_id.is_empty() {
            return Err(FinanceError::Invalid("chart is required".into()));
        }
        let suffix = format!("/statement-packages?chartId={}", escape(chart_id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        statement_packages_of(&data)
    }

    fn tax_workspace_data(
        &self,
        chart_id: Option<&str>,
        filing_month: Option<&str>,
    ) -> Result<TaxWorkspace, FinanceError> {
        let chart_id = chart_id.map(str::trim).filter(|value| !value.is_empty());
        let filing_month = filing_month
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let mut suffix = "/tax-register".to_owned();
        let mut query: Vec<String> = Vec::new();
        if let Some(chart_id) = chart_id {
            query.push(format!("chartId={}", escape(chart_id)));
        }
        if let Some(filing_month) = filing_month {
            query.push(format!("filingMonth={}", escape(filing_month)));
        }
        if !query.is_empty() {
            suffix.push('?');
            suffix.push_str(&query.join("&"));
        }
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        tax_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
            chart_id,
            filing_month,
        )
    }

    fn tax_entry_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxEntryDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let suffix = format!("/tax-entries/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["TAX_ENTRY_NOT_FOUND"])? else {
            return Ok(None);
        };
        Ok(Some(tax_entry_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    fn tax_correction_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxCorrectionDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax correction id is required".into()));
        }
        let suffix = format!("/vat-corrections/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["VAT_CORRECTION_NOT_FOUND"])? else {
            return Ok(None);
        };
        Ok(Some(tax_correction_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    fn tax_package_detail(
        &self,
        id: &str,
    ) -> Result<Option<TaxPackageDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let suffix = format!("/vat-packages/{}/entries", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["VAT_PACKAGE_NOT_FOUND"])? else {
            return Ok(None);
        };
        Ok(Some(tax_package_detail_of(
            &data_of(&reply.body)?,
            id,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?))
    }

    fn tax_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        self.post(suffix, body, &extra)
    }

    fn prepare_tax_entry_record(
        &self,
        input: &TaxEntryPrepareInput,
        key: &str,
    ) -> Result<PreparedTaxEntry, FinanceError> {
        let body = tax_entry_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/tax-entries", &body, key)?;
        prepared_tax_entry_of(&data_of(&reply.body)?)
    }

    fn decide_tax_entry_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/tax-entries/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_tax_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if approve { "approved" } else { "rejected" },
        )
    }

    fn prepare_tax_correction_record(
        &self,
        entry_id: &str,
        input: &TaxCorrectionPrepareInput,
        key: &str,
    ) -> Result<PreparedTaxCorrection, FinanceError> {
        let entry_id = entry_id.trim();
        if entry_id.is_empty() {
            return Err(FinanceError::Invalid("tax entry id is required".into()));
        }
        let body = tax_correction_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/tax-entries/{}/corrections", escape(entry_id));
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_tax_correction_of(&data_of(&reply.body)?, "prepared", 0)
    }

    fn decide_tax_correction_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<PreparedTaxCorrection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax correction id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/vat-corrections/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_tax_correction_of(
            &data_of(&reply.body)?,
            if approve { "approved" } else { "rejected" },
            expected_version,
        )
        .and_then(|decided| {
            if decided.id == id {
                Ok(decided)
            } else {
                Err(FinanceError::Unavailable(
                    "malformed tax correction decision".into(),
                ))
            }
        })
    }

    fn prepare_tax_package_record(
        &self,
        input: &TaxPackagePrepareInput,
        key: &str,
    ) -> Result<PreparedTaxPackage, FinanceError> {
        let body = tax_package_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/vat-packages", &body, key)?;
        prepared_tax_package_of(&data_of(&reply.body)?)
    }

    fn tax_package_decision(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        let want_status = match action {
            "approve" => "approved_for_export",
            "supersede" => "superseded",
            _ => "filed",
        };
        decided_tax_of(&data_of(&reply.body)?, id, expected_version, want_status)
    }

    fn export_tax_package_record(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<ExportedTaxPackage, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_review_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/export", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        exported_tax_package_of(&data_of(&reply.body)?, id, expected_version)
    }

    fn file_tax_package_record(
        &self,
        id: &str,
        input: &TaxFilingInput,
        key: &str,
    ) -> Result<DecidedTax, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("tax package id is required".into()));
        }
        let body = tax_filing_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/vat-packages/{}/file", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_tax_of(&data_of(&reply.body)?, id, input.expected_version, "filed")
    }

    fn collection_workspace_data(
        &self,
        as_of: Option<&str>,
        invoice_cursor: Option<&str>,
        case_cursor: Option<&str>,
    ) -> Result<CollectionWorkspace, FinanceError> {
        let mut query: Vec<String> = Vec::new();
        if let Some(value) = as_of {
            query.push(format!("asOf={}", escape(value)));
        }
        if let Some(value) = invoice_cursor {
            query.push(format!("invoiceCursor={}", escape(value)));
        }
        if let Some(value) = case_cursor {
            query.push(format!("caseCursor={}", escape(value)));
        }
        let suffix = if query.is_empty() {
            "/collection-cases".to_owned()
        } else {
            format!("/collection-cases?{}", query.join("&"))
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        collection_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn cash_forecast_data(
        &self,
        chart_id: &str,
        as_of: Option<&str>,
    ) -> Result<CashForecast, FinanceError> {
        let chart_id = chart_id.trim();
        if chart_id.is_empty() {
            return Err(FinanceError::Invalid("chart id is required".into()));
        }
        let mut suffix = format!("/cash-forecast?chartId={}", escape(chart_id));
        if let Some(value) = as_of {
            suffix.push_str(&format!("&asOf={}", escape(value)));
        }
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        cash_forecast_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            chart_id,
            as_of,
        )
    }

    fn collection_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        self.tax_post(suffix, body, key)
    }

    fn prepare_collection_record(
        &self,
        input: &CollectionPrepareInput,
        key: &str,
    ) -> Result<PreparedCollection, FinanceError> {
        let body = collection_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.collection_post("/collection-cases", &body, key)?;
        prepared_collection_of(&data_of(&reply.body)?)
    }

    fn revise_collection_record(
        &self,
        id: &str,
        input: &CollectionReviseInput,
        key: &str,
    ) -> Result<RevisedCollection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("collection case id is required".into()));
        }
        let body = collection_revise_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/collection-cases/{}/revise", escape(id));
        let reply = self.collection_post(&suffix, &body, key)?;
        revised_collection_of(&data_of(&reply.body)?, id)
    }

    fn decide_collection_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedCollection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("collection case id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "approve" | "cancel" | "test-deliver") {
            return Err(FinanceError::Invalid("unknown collection action".into()));
        }
        let body = collection_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/collection-cases/{}/{}", escape(id), action);
        let reply = self.collection_post(&suffix, &body, key)?;
        decided_collection_of(&data_of(&reply.body)?, id, expected_version, action)
    }

    fn bank_automation_workspace_data(
        &self,
        chart: Option<&str>,
        q: Option<&str>,
        cash_query: Option<&str>,
        bank_cursor: Option<&str>,
        cash_cursor: Option<&str>,
        group_cursor: Option<&str>,
    ) -> Result<BankAutomationWorkspace, FinanceError> {
        let mut query: Vec<String> = Vec::new();
        let push = |query: &mut Vec<String>, name: &str, value: Option<&str>| {
            if let Some(value) = value {
                let value = value.trim();
                if !value.is_empty() {
                    query.push(format!("{name}={}", escape(value)));
                }
            }
        };
        push(&mut query, "chart", chart);
        push(&mut query, "q", q);
        push(&mut query, "cashQuery", cash_query);
        push(&mut query, "bankCursor", bank_cursor);
        push(&mut query, "cashCursor", cash_cursor);
        push(&mut query, "groupCursor", group_cursor);
        let suffix = if query.is_empty() {
            "/bank-match-groups".to_owned()
        } else {
            format!("/bank-match-groups?{}", query.join("&"))
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        bank_automation_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn create_bank_csv_mapping_record(
        &self,
        input: &BankCsvMappingInput,
        key: &str,
    ) -> Result<CreatedBankCsvMapping, FinanceError> {
        let body = bank_csv_mapping_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-csv-mappings", &body, key)?;
        created_bank_csv_mapping_of(&data_of(&reply.body)?)
    }

    fn import_bank_csv_record(
        &self,
        input: &BankCsvImportInput,
        key: &str,
    ) -> Result<ImportedBankCsv, FinanceError> {
        let body = bank_csv_import_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-csv-imports", &body, key)?;
        imported_bank_csv_of(&data_of(&reply.body)?)
    }

    fn propose_bank_match_group_record(
        &self,
        input: &BankMatchGroupInput,
        key: &str,
    ) -> Result<ProposedBankMatchGroup, FinanceError> {
        let body = bank_match_group_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/bank-match-groups", &body, key)?;
        proposed_bank_match_group_of(&data_of(&reply.body)?)
    }

    fn decide_bank_match_group_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedBankMatchGroup, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("bank match group id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "confirm" | "reverse" | "reject") {
            return Err(FinanceError::Invalid("unknown bank match action".into()));
        }
        let body = bank_match_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/bank-match-groups/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_bank_match_group_of(&data_of(&reply.body)?, id, expected_version, action)
    }

    fn business_contract_workspace_data(&self) -> Result<BusinessContractWorkspace, FinanceError> {
        let reply = self.get("/business-contracts")?;
        let data = data_of(&reply.body)?;
        business_contract_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn prepare_business_contract_record(
        &self,
        input: &BusinessContractPrepareInput,
        key: &str,
    ) -> Result<PreparedBusinessContract, FinanceError> {
        let body = business_contract_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/business-contracts", &body, key)?;
        prepared_business_contract_of(&data_of(&reply.body)?)
    }

    fn decide_business_contract_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedBusinessContract, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("business contract id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "approve" | "reject" | "cancel") {
            return Err(FinanceError::Invalid("unknown business contract action".into()));
        }
        let body = collection_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/business-contracts/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_business_contract_of(&data_of(&reply.body)?, id, expected_version, action)
    }

    fn bill_business_contract_record(
        &self,
        id: &str,
        input: &BusinessBillInput,
        key: &str,
    ) -> Result<PreparedBusinessBill, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("business contract id is required".into()));
        }
        let body = business_bill_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/business-contracts/{}/bill", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_business_bill_of(&data_of(&reply.body)?, id)
    }

    fn sales_invoice_list_data(
        &self,
        filters: &SalesListFilters,
    ) -> Result<SalesInvoiceListData, FinanceError> {
        let mut query: Vec<String> = vec!["tab=invoices".to_owned()];
        let push = |query: &mut Vec<String>, name: &str, value: &Option<String>| {
            if let Some(value) = value {
                let value = value.trim();
                if !value.is_empty() {
                    query.push(format!("{name}={}", escape(value)));
                }
            }
        };
        push(&mut query, "q", &filters.q);
        push(&mut query, "status", &filters.status);
        push(&mut query, "startDate", &filters.start_date);
        push(&mut query, "endDate", &filters.end_date);
        push(&mut query, "currency", &filters.currency);
        push(&mut query, "queue", &filters.queue);
        push(&mut query, "cursor", &filters.cursor);
        let suffix = format!("/sales/invoices?{}", query.join("&"));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        sales_invoice_list_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
        )
    }

    fn create_sales_invoice_record(
        &self,
        input: &SalesInvoiceCreateInput,
        key: &str,
    ) -> Result<CreatedSalesInvoice, FinanceError> {
        let body = sales_invoice_create_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/sales/invoices", &body, key)?;
        created_sales_invoice_of(&data_of(&reply.body)?)
    }

    fn sales_defaults_workspace_data(&self) -> Result<SalesDefaultsWorkspaceData, FinanceError> {
        let reply = self.get("/sales/defaults")?;
        let data = data_of(&reply.body)?;
        sales_defaults_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    fn prepare_sales_defaults_record(
        &self,
        input: &SalesDefaultsPrepareInput,
        key: &str,
    ) -> Result<SalesDefaultsOutcome, FinanceError> {
        let body = sales_defaults_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.tax_post("/sales/defaults", &body, key)?;
        let outcome = sales_defaults_outcome_of(&data_of(&reply.body)?)?;
        if outcome.status != "draft" || outcome.version != 1 {
            return Err(FinanceError::Unavailable("malformed prepared sales defaults".into()));
        }
        Ok(outcome)
    }

    fn decide_sales_defaults_record(
        &self,
        id: &str,
        input: &SalesDefaultsDecideInput,
        key: &str,
    ) -> Result<SalesDefaultsOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("sales defaults id is required".into()));
        }
        let body = sales_defaults_decide_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/sales/defaults/{}/decide", escape(id));
        let reply = self.tax_post(&suffix, &body, key)?;
        let outcome = sales_defaults_outcome_of(&data_of(&reply.body)?)?;
        let wanted = input
            .expected_version
            .checked_add(1)
            .ok_or_else(|| FinanceError::Unavailable("malformed sales defaults decision".into()))?;
        let want_status = if input.action == "approve" { "approved" } else { "rejected" };
        if outcome.id != id || outcome.status != want_status || outcome.version != wanted {
            return Err(FinanceError::Unavailable("malformed sales defaults decision".into()));
        }
        Ok(outcome)
    }

    fn sales_receipt_data(&self, id: &str) -> Result<Option<SalesReceiptDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("sales receipt id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["RECEIPT_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let malformed = || FinanceError::Unavailable("malformed sales receipt".into());
        let receipt = sales_receipt_detail_of(&data, id).ok_or_else(malformed)?;
        Ok(Some(receipt))
    }

    fn sales_receipt_export_data(
        &self,
        id: &str,
    ) -> Result<Option<SalesReceiptExportData>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("sales receipt id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}/export", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["RECEIPT_NOT_FOUND"])? else {
            return Ok(None);
        };
        let export = sales_receipt_export_of(&data_of(&reply.body)?)
            .ok_or_else(|| FinanceError::Unavailable("malformed sales receipt export".into()))?;
        Ok(Some(export))
    }

    fn issue_sales_receipt_record(
        &self,
        payment_id: &str,
        key: &str,
    ) -> Result<IssuedSalesReceipt, FinanceError> {
        let payment_id = payment_id.trim();
        if payment_id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        let suffix = format!("/sales/receipts/{}/issue", escape(payment_id));
        let reply = self.tax_post(&suffix, "{}", key)?;
        issued_sales_receipt_of(&data_of(&reply.body)?, payment_id)
    }

    fn prepare_business_bill_revision_record(
        &self,
        bill_id: &str,
        input: &BusinessBillRevisionInput,
        key: &str,
    ) -> Result<PreparedBusinessBill, FinanceError> {
        let bill_id = bill_id.trim();
        if bill_id.is_empty() {
            return Err(FinanceError::Invalid("business bill id is required".into()));
        }
        let body = business_bill_revision_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/business-bills/{}/revisions", escape(bill_id));
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_business_bill_of(&data_of(&reply.body)?, bill_id)
    }

    fn prepare_business_bill_correction_record(
        &self,
        bill_id: &str,
        input: &BusinessBillCorrectionInput,
        key: &str,
    ) -> Result<PreparedBillingCorrection, FinanceError> {
        let bill_id = bill_id.trim();
        if bill_id.is_empty() {
            return Err(FinanceError::Invalid("business bill id is required".into()));
        }
        let body = business_bill_correction_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/business-bills/{}/corrections", escape(bill_id));
        let reply = self.tax_post(&suffix, &body, key)?;
        prepared_billing_correction_of(&data_of(&reply.body)?, bill_id)
    }

    fn decide_business_bill_correction_record(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedBillingCorrection, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("billing correction id is required".into()));
        }
        let action = action.trim();
        if !matches!(action, "post" | "reject") {
            return Err(FinanceError::Invalid("unknown billing correction action".into()));
        }
        let body = billing_correction_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/billing-corrections/{}/{}", escape(id), action);
        let reply = self.tax_post(&suffix, &body, key)?;
        decided_billing_correction_of(&data_of(&reply.body)?, id, expected_version, action)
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

    fn accrual_detail_source(&self) -> Result<Option<AccrualWorkspace>, FinanceError> {
        match self.accrual_workspace() {
            Ok(workspace) => Ok(Some(workspace)),
            Err(FinanceError::Forbidden(_) | FinanceError::Unauthorized) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn accrual_schedule_detail(
        &self,
        id: &str,
    ) -> Result<AccrualScheduleDetailOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "accrual schedule id is required".into(),
            ));
        }
        match self.accrual_detail_source()? {
            Some(workspace) => Ok(accrual_schedule_detail_of(&workspace, id)),
            None => Ok(AccrualScheduleDetailOutcome::Denied),
        }
    }

    fn accrual_run_detail(&self, id: &str) -> Result<AccrualRunDetailOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("accrual run id is required".into()));
        }
        match self.accrual_detail_source()? {
            Some(workspace) => Ok(accrual_run_detail_of(&workspace, id)),
            None => Ok(AccrualRunDetailOutcome::Denied),
        }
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
        let held = self.held_context();
        let company = held.as_ref().map(|held| held.company().to_owned());
        let stamp = ContextIdentity::stamp_with_user(&held, self.context_user.as_deref());
        let suffix = format!("/periods/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PERIOD_NOT_FOUND"])? else {
            return Err(FinanceError::NotFound);
        };
        let data = data_of(&reply.body)?;
        let workspace = period_close_workspace_of(
            &data,
            id,
            company.as_deref(),
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )?;
        if self.stamp_live(&stamp) {
            Ok(workspace)
        } else {
            Err(FinanceError::Unavailable(STALE_SCOPE.into()))
        }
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
    Stale,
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
            FetchError::Stale => FinanceError::Unavailable(STALE_SCOPE.into()),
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
    text_of(row, key).map(str::to_owned)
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
    date_days(text).is_some_and(|_| !text.starts_with("0000-"))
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

fn created_of(data: &Value, key: &str) -> Result<CreatedJournal, FinanceError> {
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
    let created = CreatedJournal {
        id: text("id")?,
        number: text("number")?,
        status: text("status")?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        debit_minor,
        credit_minor,
        base_currency,
    };
    if created.id != format!("journal-{key}") || created.number != format!("J-{key}") {
        return Err(malformed());
    }
    Ok(created)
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

fn supplier_batch_of(row: &Value) -> Option<SupplierBatch> {
    let count = |key: &str| match row.get(key) {
        None | Some(Value::Null) => Some(0),
        Some(value) => value
            .as_i64()
            .filter(|amount| (0..=MAX_MINOR).contains(amount)),
    };
    Some(SupplierBatch {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        company_id: req_text(row, "company_id").filter(|value| !value.is_empty())?,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        bank_account_id: req_text(row, "bank_account_id").filter(|value| !value.is_empty())?,
        planned_date: req_text(row, "planned_date").filter(|value| valid_date(value))?,
        status: req_text(row, "status").filter(|value| {
            matches!(
                value.as_str(),
                "draft" | "approved" | "exported" | "cancelled"
            )
        })?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        pending_count: count("pending_count")?,
        failed_count: count("failed_count")?,
        unknown_count: count("unknown_count")?,
    })
}

fn supplier_batches_of(
    rows: &[Value],
    company: Option<&str>,
) -> Result<Vec<SupplierBatch>, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed supplier batch row".into());
    if rows.len() > 200 {
        return Err(malformed());
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let batch = supplier_batch_of(row).ok_or_else(malformed)?;
        if company.is_some_and(|wanted| wanted != batch.company_id) {
            return Err(malformed());
        }
        if out.iter().any(|seen: &SupplierBatch| seen.id == batch.id) {
            return Err(malformed());
        }
        out.push(batch);
    }
    Ok(out)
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

pub fn payment_create_amount_minor(text: &str) -> Option<i64> {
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
    if fraction.len() > 2 && fraction[2..].bytes().any(|byte| byte != b'0') {
        return None;
    }
    let normalized = if fraction.len() > 2 {
        format!("{whole}.{}", &fraction[..2])
    } else {
        text.to_owned()
    };
    parse_minor(&normalized)
}

pub fn validate_payment_create(input: &PaymentCreateInput) -> Result<(), String> {
    if input.kind == "refund" {
        return Err(
            "Refunds are prepared from the Refunds tab, not as a payment draft.".into(),
        );
    }
    if !matches!(input.kind.as_str(), "payment" | "receipt") {
        return Err("Choose payment or receipt.".into());
    }
    if input.payment_number.trim().is_empty()
        || input.payment_number.trim().encode_utf16().count() > 128
    {
        return Err("Enter the payment number.".into());
    }
    if !valid_date(input.payment_date.trim()) {
        return Err("Choose a valid payment date.".into());
    }
    let currency = input.currency.trim();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic())
    {
        return Err("Use a three-letter currency code.".into());
    }
    if !payment_create_amount_minor(&input.amount).is_some_and(|minor| minor > 0) {
        return Err(
            "Enter an amount greater than zero, with at most two decimal places.".into(),
        );
    }
    let required = |value: &Option<String>| {
        value.as_ref().is_some_and(|text| {
            !text.trim().is_empty() && text.trim().encode_utf16().count() <= 128
        })
    };
    if !required(&input.party_id) {
        return Err("Select the customer or supplier.".into());
    }
    if !required(&input.bank_account) {
        return Err("Select the bank ledger account.".into());
    }
    for value in [&input.settlement_invoice_id, &input.correction_payment_id] {
        if let Some(text) = value {
            if !(1..=128).contains(&text.trim().encode_utf16().count()) {
                return Err(
                    "Choose a recorded invoice or payment, or leave it unset.".into(),
                );
            }
        }
    }
    Ok(())
}

pub fn payment_create_body(input: &PaymentCreateInput) -> Result<String, String> {
    validate_payment_create(input)?;
    let mut body = serde_json::json!({
        "partyId": input.party_id.as_deref().unwrap_or_default().trim(),
        "kind": input.kind,
        "paymentNumber": input.payment_number.trim(),
        "paymentDate": input.payment_date.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "amount": input.amount.trim(),
        "bankAccount": input.bank_account.as_deref().unwrap_or_default().trim(),
    });
    if let Some(value) = &input.settlement_invoice_id {
        body["settlementInvoiceId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.correction_payment_id {
        body["correctionPaymentId"] = Value::String(value.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn payment_create_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-payment-create", &[nonce]))
}

fn created_payment_of(data: &Value) -> Result<CreatedPayment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created payment".into());
    let created = CreatedPayment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        amount: req_text(data, "amount")
            .filter(|value| {
                payment_create_amount_minor(value).is_some_and(|minor| minor > 0)
            })
            .ok_or_else(malformed)?,
        outstanding: req_text(data, "outstanding")
            .filter(|value| payment_create_amount_minor(value).is_some())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        settlement_invoice_id: opt_present_text(data, "settlementInvoiceId")
            .map_err(|_| malformed())?,
        correction_payment_id: opt_present_text(data, "correctionPaymentId")
            .map_err(|_| malformed())?,
    };
    if created.status != "draft" {
        return Err(malformed());
    }
    Ok(created)
}

pub fn validate_expense_create(input: &ExpenseCreateInput) -> Result<(), String> {
    let kind = input.request_kind.trim();
    if !kind.is_empty() && !matches!(kind, "expense" | "payment") {
        return Err("Choose expense or payment.".into());
    }
    let optional = |value: &Option<String>, max: usize, message: &str| -> Result<(), String> {
        if let Some(text) = value {
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.encode_utf16().count() > max {
                return Err(message.into());
            }
        }
        Ok(())
    };
    optional(
        &input.person_id,
        200,
        "Person is too long - shorten it, then try again.",
    )?;
    optional(
        &input.merchant,
        200,
        "Merchant is too long - shorten it, then try again.",
    )?;
    optional(
        &input.receipt_reference,
        100,
        "Receipt reference is too long - shorten it, then try again.",
    )?;
    optional(
        &input.category_account_id,
        200,
        "Category account is too long - shorten it, then try again.",
    )?;
    optional(
        &input.payee_party_id,
        160,
        "Payee is too long - shorten it, then try again.",
    )?;
    if let Some(date) = input.expense_date.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        if !valid_date(date) {
            return Err("Enter the expense date as YYYY-MM-DD, or leave it blank.".into());
        }
    }
    if input.business_purpose.trim().encode_utf16().count() > 2000 {
        return Err("Business purpose is too long - shorten it, then try again.".into());
    }
    if let Some(currency) = input
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            return Err("Use a three-letter currency code.".into());
        }
    }
    let amount = input.amount.trim();
    if !amount.is_empty() && !parse_minor(amount).is_some_and(|minor| minor > 0) {
        return Err(
            "Enter an amount greater than zero, with at most two decimal places.".into(),
        );
    }
    if let Some(tax) = input.tax.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        if parse_minor(tax).is_none() {
            return Err("Enter tax as an amount with at most two decimal places.".into());
        }
    }
    Ok(())
}

pub fn expense_create_body(input: &ExpenseCreateInput) -> Result<String, String> {
    validate_expense_create(input)?;
    let mut body = serde_json::json!({
        "businessPurpose": input.business_purpose.trim(),
    });
    let kind = input.request_kind.trim();
    if !kind.is_empty() {
        body["requestKind"] = Value::String(kind.to_owned());
    }
    let put = |body: &mut Value, key: &str, value: &Option<String>| {
        if let Some(text) = value
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            body[key] = Value::String(text.to_owned());
        }
    };
    put(&mut body, "personId", &input.person_id);
    put(&mut body, "expenseDate", &input.expense_date);
    put(&mut body, "merchant", &input.merchant);
    put(&mut body, "receiptReference", &input.receipt_reference);
    put(&mut body, "categoryAccountId", &input.category_account_id);
    put(&mut body, "payeePartyId", &input.payee_party_id);
    if let Some(currency) = input
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        body["currency"] = Value::String(currency.to_uppercase());
    }
    let amount = input.amount.trim();
    if !amount.is_empty() {
        body["amount"] = Value::String(amount.to_owned());
    }
    if let Some(tax) = input.tax.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
        body["tax"] = Value::String(tax.to_owned());
    }
    Ok(body.to_string())
}

fn created_expense_of(data: &Value) -> Result<CreatedExpense, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created expense".into());
    let stage = opt_present_text(data, "stage").map_err(|_| malformed())?;
    if stage.as_deref().is_some_and(|value| value != "draft") {
        return Err(malformed());
    }
    let created = CreatedExpense {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        stage,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if created.status != "draft" {
        return Err(malformed());
    }
    Ok(created)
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

fn fixed_asset_of(row: &Value) -> Option<FixedAsset> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "in_service" | "impaired" | "retired") {
        return None;
    }
    let cost = req_minor(row, "cost_minor").filter(|value| (0..=MAX_MINOR).contains(value))?;
    let residual =
        req_minor(row, "residual_minor").filter(|value| (0..=MAX_MINOR).contains(value))?;
    let in_service_date = req_text(row, "in_service_date").filter(|value| valid_date(value))?;
    let currency = req_text(row, "currency").filter(|value| value.chars().count() == 3)?;
    let version = req_minor(row, "version").filter(|value| *value >= 1)?;
    let useful =
        req_minor(row, "useful_life_months").filter(|value| (1..=1200).contains(value))?;
    let accumulated = req_minor(row, "accumulated_depreciation_minor")?;
    if accumulated < 0 || accumulated > MAX_MINOR {
        return None;
    }
    Some(FixedAsset {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        asset_number: req_text(row, "asset_number").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        account_id: req_text(row, "account_id").filter(|value| !value.is_empty())?,
        depreciation_account_id: opt_str(row, "depreciation_account_id")
            .filter(|value| !value.is_empty()),
        depreciation_expense_account_id: opt_str(row, "depreciation_expense_account_id")
            .filter(|value| !value.is_empty()),
        currency,
        cost_minor: cost,
        residual_minor: residual,
        useful_life_months: useful,
        in_service_date,
        accumulated_depreciation_minor: accumulated,
        activation_journal_id: opt_str(row, "activation_journal_id")
            .filter(|value| !value.is_empty()),
        status,
        created_by: opt_str(row, "created_by").filter(|value| !value.is_empty()),
        version,
    })
}

fn fixed_asset_events_of(data: &Value) -> Option<Vec<FixedAssetEvent>> {
    let rows = data.get("events")?.as_array()?;
    rows.iter()
        .map(|row| {
            let event_type = req_text(row, "event_type")?;
            if !matches!(
                event_type.as_str(),
                "created"
                    | "edited"
                    | "cancelled"
                    | "activated"
                    | "depreciated"
                    | "disposal_prepared"
                    | "disposal_cancelled"
                    | "disposed"
            ) {
                return None;
            }
            Some(FixedAssetEvent {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                event_type,
                asset_version: req_minor(row, "asset_version").filter(|value| *value >= 1)?,
                actor_id: req_text(row, "actor_id").filter(|value| !value.is_empty())?,
            })
        })
        .collect()
}

fn fixed_asset_depreciations_of(data: &Value) -> Option<Vec<FixedAssetDepreciation>> {
    let rows = data.get("depreciations")?.as_array()?;
    rows.iter()
        .map(|row| {
            let month = req_text(row, "depreciation_month")?;
            let valid_month = month.len() == 7
                && month.as_bytes()[4] == b'-'
                && month[..4].bytes().all(|byte| byte.is_ascii_digit())
                && month[5..]
                    .parse::<i64>()
                    .is_ok_and(|value| (1..=12).contains(&value));
            if !valid_month {
                return None;
            }
            Some(FixedAssetDepreciation {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                depreciation_month: month,
                amount_minor: req_minor(row, "amount_minor")
                    .filter(|value| *value > 0)?,
                journal_id: req_text(row, "journal_id").filter(|value| !value.is_empty())?,
            })
        })
        .collect()
}

fn fixed_asset_disposals_of(data: &Value) -> Option<Vec<FixedAssetDisposal>> {
    let rows = data.get("disposals")?.as_array()?;
    rows.iter()
        .map(|row| {
            let status = req_text(row, "status")?;
            if !matches!(status.as_str(), "draft" | "posted" | "cancelled") {
                return None;
            }
            let proceeds = req_minor(row, "proceeds_minor")?;
            let proceeds_account_id =
                opt_str(row, "proceeds_account_id").filter(|value| !value.is_empty());
            if proceeds < 0 || (proceeds > 0 && proceeds_account_id.is_none()) {
                return None;
            }
            Some(FixedAssetDisposal {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                status,
                proceeds_minor: proceeds,
                proceeds_account_id,
                journal_id: opt_str(row, "journal_id").filter(|value| !value.is_empty()),
                entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
                created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
                version: req_minor(row, "version").filter(|value| *value >= 1)?,
            })
        })
        .collect()
}

fn written_fixed_asset_of(
    data: &Value,
    created: bool,
    expected_version: i64,
) -> Result<WrittenFixedAsset, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed asset write".into());
    let written = WrittenFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        cost: req_text(data, "cost")
            .filter(|value| payment_create_amount_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    let wanted = if created {
        1
    } else {
        expected_version.checked_add(1).ok_or_else(malformed)?
    };
    if written.status != "draft" || written.version != wanted {
        return Err(malformed());
    }
    Ok(written)
}

fn decided_fixed_asset_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
    want_journal: bool,
) -> Result<DecidedFixedAsset, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed asset decision".into());
    let decided = DecidedFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: opt_str(data, "journalId").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id
        || decided.status != want_status
        || decided.version != wanted
        || (want_journal && decided.journal_id.is_none())
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn depreciated_fixed_asset_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<DepreciatedFixedAsset, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed fixed asset depreciation".into());
    let posted = DepreciatedFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: req_text(data, "journalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        amount: req_text(data, "amount")
            .filter(|value| payment_create_amount_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if posted.id != id || posted.status != "posted" || posted.version != wanted {
        return Err(malformed());
    }
    Ok(posted)
}

fn prepared_fixed_disposal_of(
    data: &Value,
    asset_id: &str,
) -> Result<PreparedFixedDisposal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared fixed disposal".into());
    let prepared = PreparedFixedDisposal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        asset_id: req_text(data, "assetId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    if prepared.asset_id != asset_id || prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_fixed_disposal_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    post: bool,
) -> Result<DecidedFixedDisposal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed disposal decision".into());
    let decided = DecidedFixedDisposal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        asset_id: req_text(data, "assetId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: opt_str(data, "journalId").filter(|value| !value.is_empty()),
        asset_version: match data.get("assetVersion") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_i64()
                    .filter(|number| *number >= 1)
                    .ok_or_else(malformed)?,
            ),
        },
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if post { "posted" } else { "cancelled" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    if post && (decided.journal_id.is_none() || decided.asset_version.is_none()) {
        return Err(malformed());
    }
    Ok(decided)
}

fn fixed_text_ok(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.trim().encode_utf16().count())
}

fn fixed_account_ok(value: &Option<String>) -> bool {
    value
        .as_ref()
        .is_none_or(|text| !text.trim().is_empty() && text.trim().encode_utf16().count() <= 128)
}

pub fn validate_fixed_asset_create(input: &FixedAssetCreateInput) -> Result<(), String> {
    if !fixed_text_ok(&input.asset_number, 64) {
        return Err("Enter an asset number of at most 64 characters.".into());
    }
    if !fixed_text_ok(&input.name, 200) {
        return Err("Enter an asset name of at most 200 characters.".into());
    }
    if input.account_id.trim().is_empty() {
        return Err("Choose the acquisition cost account.".into());
    }
    if !fixed_account_ok(&input.depreciation_account_id)
        || !fixed_account_ok(&input.depreciation_expense_account_id)
    {
        return Err("Choose the depreciation accounts, or leave them unset.".into());
    }
    if let Some(text) = &input.depreciation_account_id {
        if text.trim() == input.account_id.trim() {
            return Err("The accumulated depreciation account must differ from the cost account.".into());
        }
    }
    if let Some(text) = &input.depreciation_expense_account_id {
        if text.trim() == input.account_id.trim()
            || input.depreciation_account_id.as_ref().is_some_and(|acc| {
                acc.trim() == text.trim()
            })
        {
            return Err("The depreciation expense account must differ from the other asset accounts.".into());
        }
    }
    let currency = input.currency.trim();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    let cost = payment_create_amount_minor(&input.cost)
        .filter(|minor| *minor > 0)
        .ok_or_else(|| {
            "Enter a cost greater than zero, with at most two decimal places.".to_owned()
        })?;
    let residual = payment_create_amount_minor(&input.residual).ok_or_else(|| {
        "Enter a residual value of zero or more, with at most two decimal places.".to_owned()
    })?;
    if residual > cost {
        return Err("The residual value cannot exceed the cost.".into());
    }
    if !(1..=1200).contains(&input.useful_life_months) {
        return Err("Use a useful life between 1 and 1,200 months.".into());
    }
    if !valid_date(input.in_service_date.trim()) {
        return Err("Choose a valid in-service date.".into());
    }
    Ok(())
}

fn fixed_asset_create_value(input: &FixedAssetCreateInput) -> Value {
    let mut body = serde_json::json!({
        "assetNumber": input.asset_number.trim(),
        "name": input.name.trim(),
        "accountId": input.account_id.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "cost": input.cost.trim(),
        "residual": input.residual.trim(),
        "usefulLifeMonths": input.useful_life_months,
        "inServiceDate": input.in_service_date.trim(),
    });
    if let Some(value) = &input.depreciation_account_id {
        body["depreciationAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.depreciation_expense_account_id {
        body["depreciationExpenseAccountId"] = Value::String(value.trim().to_owned());
    }
    body
}

pub fn fixed_asset_create_body(input: &FixedAssetCreateInput) -> Result<String, String> {
    validate_fixed_asset_create(input)?;
    Ok(fixed_asset_create_value(input).to_string())
}

pub fn validate_fixed_asset_edit(input: &FixedAssetEditInput) -> Result<(), String> {
    validate_fixed_asset_create(&input.create)?;
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then edit it again.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a revision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_edit_body(input: &FixedAssetEditInput) -> Result<String, String> {
    validate_fixed_asset_edit(input)?;
    let mut body = fixed_asset_create_value(&input.create);
    body["expectedVersion"] = Value::from(input.expected_version);
    body["reason"] = Value::String(input.reason.trim().to_owned());
    Ok(body.to_string())
}

pub fn validate_fixed_asset_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the asset, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_fixed_asset_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_activate(
    input: &FixedAssetActivateInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then recognize it again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if input.offset_account_id.trim().is_empty() {
        return Err("Choose the acquisition offset account.".into());
    }
    if !(3..=2000).contains(&input.evidence_ref.trim().encode_utf16().count()) {
        return Err("Give acquisition evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_activate_body(
    input: &FixedAssetActivateInput,
) -> Result<String, String> {
    validate_fixed_asset_activate(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "offsetAccountId": input.offset_account_id.trim(),
        "evidenceRef": input.evidence_ref.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_depreciate(
    input: &FixedAssetDepreciateInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then post depreciation again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    Ok(())
}

pub fn fixed_asset_depreciate_body(
    input: &FixedAssetDepreciateInput,
) -> Result<String, String> {
    validate_fixed_asset_depreciate(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_disposal(
    input: &FixedAssetDisposalInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then prepare the disposal again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    let proceeds = payment_create_amount_minor(&input.proceeds).ok_or_else(|| {
        "Enter disposal proceeds of zero or more, with at most two decimal places.".to_owned()
    })?;
    if proceeds > 0
        && input.proceeds_account_id.as_ref().is_none_or(|text| text.trim().is_empty())
    {
        return Err("Positive proceeds need a destination account.".into());
    }
    if input.gain_account_id.trim().is_empty() {
        return Err("Choose the gain account.".into());
    }
    if input.loss_account_id.trim().is_empty() {
        return Err("Choose the loss account.".into());
    }
    if !(3..=2000).contains(&input.evidence_ref.trim().encode_utf16().count()) {
        return Err("Give disposal evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_disposal_body(
    input: &FixedAssetDisposalInput,
) -> Result<String, String> {
    validate_fixed_asset_disposal(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "proceeds": input.proceeds.trim(),
        "gainAccountId": input.gain_account_id.trim(),
        "lossAccountId": input.loss_account_id.trim(),
        "evidenceRef": input.evidence_ref.trim(),
    });
    if let Some(value) = &input.proceeds_account_id {
        if !value.trim().is_empty() {
            body["proceedsAccountId"] = Value::String(value.trim().to_owned());
        }
    }
    Ok(body.to_string())
}

fn fixed_nonce_key(prefix: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(prefix, &[nonce]))
}

pub fn fixed_asset_create_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-create", nonce)
}

pub fn fixed_asset_edit_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-edit", nonce)
}

pub fn fixed_asset_cancel_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-cancel", nonce)
}

pub fn fixed_asset_activate_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-activate", nonce)
}

pub fn fixed_asset_depreciate_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-depreciate", nonce)
}

pub fn fixed_disposal_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-disposal-prepare", nonce)
}

pub fn fixed_disposal_decision_key(post: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if post {
            "finance-asset-disposal-post"
        } else {
            "finance-asset-disposal-cancel"
        },
        nonce,
    )
}

fn instrument_account_of(row: &Value) -> Option<InstrumentAccount> {
    Some(InstrumentAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        chart_name: req_text(row, "chart_name").unwrap_or_default(),
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        currency: opt_str(row, "currency")
            .filter(|value| value.chars().count() == 3),
        category: req_text(row, "category")?,
        control_kind: req_text(row, "control_kind")?,
    })
}

fn instrument_bank_of(row: &Value) -> Option<InstrumentBank> {
    Some(InstrumentBank {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        transaction_date: req_text(row, "transaction_date")
            .filter(|value| valid_date(value))?,
        external_id: req_text(row, "external_id")?,
        bank_account: req_text(row, "bank_account")?,
    })
}

fn instrument_period_of(row: &Value) -> Option<InstrumentPeriod> {
    Some(InstrumentPeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
    })
}

pub fn instrument_money_minor(text: &str) -> Option<i64> {
    parse_minor(text.trim())
}

fn instrument_json_text(row: &Value, key: &str) -> Option<Value> {
    let raw = req_text(row, key)?;
    serde_json::from_str(&raw).ok()
}

fn instrument_content_of(row: &Value) -> Option<InstrumentContent> {
    let dimensions_row = row.get("dimensions")?.as_object()?;
    let mut dimensions: Vec<(String, String)> = Vec::new();
    for (code, value) in dimensions_row {
        dimensions.push((code.clone(), value.as_str()?.to_owned()));
    }
    dimensions.sort();
    Some(InstrumentContent {
        kind: req_text(row, "kind")?,
        number: req_text(row, "number")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chartId")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        start_date: req_text(row, "startDate").filter(|value| valid_date(value))?,
        first_due_date: opt_str(row, "firstDueDate")
            .filter(|value| valid_date(value)),
        months: req_minor(row, "months").filter(|value| (1..=240).contains(value))?,
        annual_rate_bps: req_minor(row, "annualRateBps")
            .filter(|value| (0..=100_000).contains(value))?,
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        principal: opt_str(row, "principal").filter(|value| {
            instrument_money_minor(value).is_some_and(|minor| minor > 0)
        }),
        bank_account_id: req_text(row, "bankAccountId")?,
        liability_account_id: req_text(row, "liabilityAccountId")?,
        interest_account_id: req_text(row, "interestAccountId")?,
        right_of_use_account_id: opt_str(row, "rightOfUseAccountId")
            .filter(|value| !value.is_empty()),
        accumulated_account_id: opt_str(row, "accumulatedAccountId")
            .filter(|value| !value.is_empty()),
        depreciation_account_id: opt_str(row, "depreciationAccountId")
            .filter(|value| !value.is_empty()),
        dimensions,
        reason: req_text(row, "reason")?,
    })
}

fn instrument_schedule_row_of(row: &Value) -> Option<InstrumentScheduleRow> {
    Some(InstrumentScheduleRow {
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        due_date: req_text(row, "dueDate").filter(|value| valid_date(value))?,
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        interest: req_text(row, "interest")
            .filter(|value| instrument_money_minor(value).is_some())?,
        principal: req_text(row, "principal")
            .filter(|value| instrument_money_minor(value).is_some())?,
        closing: req_text(row, "closing")
            .filter(|value| instrument_money_minor(value).is_some())?,
        depreciation: req_text(row, "depreciation")
            .filter(|value| instrument_money_minor(value).is_some())?,
    })
}

fn instrument_schedule_of(row: &Value) -> Option<InstrumentSchedule> {
    let principal = req_text(row, "principal")?;
    if instrument_money_minor(&principal).is_none_or(|minor| minor <= 0) {
        return None;
    }
    let rows_raw = row.get("rows")?.as_array()?;
    if rows_raw.is_empty() || rows_raw.len() > 240 {
        return None;
    }
    let mut rows = Vec::new();
    for (index, item) in rows_raw.iter().enumerate() {
        let parsed = instrument_schedule_row_of(item)?;
        if parsed.ordinal != index as i64 + 1 {
            return None;
        }
        rows.push(parsed);
    }
    Some(InstrumentSchedule { principal, rows })
}

fn instrument_edition_of(row: &Value) -> Option<InstrumentEdition> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "active" | "closed" | "superseded" | "rejected"
    ) {
        return None;
    }
    let kind = req_text(row, "kind")?;
    if !matches!(kind.as_str(), "lease" | "loan") {
        return None;
    }
    let content_value = instrument_json_text(row, "content_json")?;
    let content = instrument_content_of(&content_value)?;
    if content.kind != kind {
        return None;
    }
    let schedule_value = instrument_json_text(row, "schedule_json")?;
    let schedule = instrument_schedule_of(&schedule_value)?;
    let number = req_text(row, "number").filter(|value| !value.is_empty())?;
    if content.number != number {
        return None;
    }
    Some(InstrumentEdition {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        root_id: req_text(row, "root_id").filter(|value| !value.is_empty())?,
        parent_id: opt_str(row, "parent_id").filter(|value| !value.is_empty()),
        kind,
        number,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        content,
        schedule,
        activation_journal_id: opt_str(row, "activation_journal_id")
            .filter(|value| !value.is_empty()),
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        reason: req_text(row, "reason")?,
    })
}

fn instrument_run_result_of(row: &Value) -> Option<InstrumentRunResult> {
    Some(InstrumentRunResult {
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        interest: req_text(row, "interest")
            .filter(|value| instrument_money_minor(value).is_some())?,
        principal: req_text(row, "principal")
            .filter(|value| instrument_money_minor(value).is_some())?,
        closing: req_text(row, "closing")
            .filter(|value| instrument_money_minor(value).is_some())?,
    })
}

fn instrument_run_of(row: &Value) -> Option<InstrumentRun> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "reversed"
    ) {
        return None;
    }
    let kind = req_text(row, "kind")?;
    if !matches!(kind.as_str(), "payment" | "payoff") {
        return None;
    }
    let input_value = instrument_json_text(row, "input_json")?;
    let result_value = instrument_json_text(row, "result_json")?;
    let result = instrument_run_result_of(&result_value)?;
    if req_text(&input_value, "kind").as_deref() != Some(kind.as_str()) {
        return None;
    }
    let bank_transaction_id = req_text(&input_value, "bankTransactionId")?;
    if req_text(row, "bank_transaction_id").as_deref() != Some(bank_transaction_id.as_str()) {
        return None;
    }
    Some(InstrumentRun {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        instrument_id: req_text(row, "instrument_id")?,
        kind,
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        period_id: req_text(&input_value, "periodId")?,
        entry_date: req_text(&input_value, "entryDate")
            .filter(|value| valid_date(value))?,
        bank_transaction_id,
        bank_version: req_minor(&input_value, "bankVersion")
            .filter(|value| *value >= 1)?,
        reason: req_text(&input_value, "reason")?,
        result,
        journal_id: opt_str(row, "journal_id").filter(|value| !value.is_empty()),
        reversal_journal_id: opt_str(row, "reversal_journal_id")
            .filter(|value| !value.is_empty()),
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
    })
}

fn instrument_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<InstrumentWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed instrument workspace".into());
    let editions_raw = data
        .get("editions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut editions = Vec::new();
    for row in editions_raw {
        editions.push(instrument_edition_of(row).ok_or_else(malformed)?);
    }
    let runs_raw = data
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut runs = Vec::new();
    for row in runs_raw {
        runs.push(instrument_run_of(row).ok_or_else(malformed)?);
    }
    let accounts_raw = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut accounts = Vec::new();
    for row in accounts_raw {
        accounts.push(instrument_account_of(row).ok_or_else(malformed)?);
    }
    let periods_raw = data
        .get("periods")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut periods = Vec::new();
    for row in periods_raw {
        periods.push(instrument_period_of(row).ok_or_else(malformed)?);
    }
    let bank_raw = data
        .get("bank")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut bank = Vec::new();
    for row in bank_raw {
        bank.push(instrument_bank_of(row).ok_or_else(malformed)?);
    }
    Ok(InstrumentWorkspace {
        editions,
        runs,
        accounts,
        periods,
        bank,
        access,
        viewer_id,
    })
}

fn prepared_instrument_of(data: &Value) -> Result<PreparedInstrument, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared instrument".into());
    let prepared = PreparedInstrument {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        principal: req_text(data, "principal")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_instrument_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
    want_journal: bool,
) -> Result<DecidedInstrument, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed instrument decision".into());
    let decided = DecidedInstrument {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: opt_str(data, "journalId").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id
        || decided.status != want_status
        || decided.version != wanted
        || (want_journal && decided.journal_id.is_none())
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn prepared_instrument_run_of(
    data: &Value,
) -> Result<PreparedInstrumentRun, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed prepared instrument payment".into());
    let result_row = data.get("result").ok_or_else(malformed)?;
    let prepared = PreparedInstrumentRun {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        result: instrument_run_result_of(result_row).ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn reversed_instrument_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedInstrument, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed reversed instrument payment".into());
    let reversed = ReversedInstrument {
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

fn instrument_text(input: &str, max: usize) -> bool {
    (1..=max).contains(&input.trim().encode_utf16().count())
}

fn instrument_positive_money(text: &str) -> bool {
    instrument_money_minor(text).is_some_and(|minor| minor > 0)
}

pub fn validate_instrument_prepare(input: &InstrumentPrepareInput) -> Result<(), String> {
    if !matches!(input.kind.trim(), "lease" | "loan") {
        return Err("Choose lease or loan.".into());
    }
    if !instrument_text(&input.number, 100) {
        return Err("Enter an instrument number of at most 100 characters.".into());
    }
    if !instrument_text(&input.name, 200) {
        return Err("Enter an instrument name of at most 200 characters.".into());
    }
    if input.chart_id.trim().is_empty() {
        return Err("Choose the chart.".into());
    }
    let currency = input.currency.trim();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    if !valid_date(input.start_date.trim()) {
        return Err("Choose a valid start date.".into());
    }
    if let Some(first_due) = &input.first_due_date {
        if !valid_date(first_due.trim())
            || first_due.trim() <= input.start_date.trim()
        {
            return Err("First due date must be a valid date after the start date.".into());
        }
    }
    if !(1..=240).contains(&input.months) {
        return Err("Use a term between 1 and 240 months.".into());
    }
    if !(0..=100_000).contains(&input.annual_rate_bps) {
        return Err("Enter an annual rate between 0 and 1,000.00%.".into());
    }
    if !instrument_positive_money(&input.payment) {
        return Err("Enter a monthly payment greater than zero, with at most two decimal places.".into());
    }
    if input.bank_account_id.trim().is_empty() {
        return Err("Choose the bank account.".into());
    }
    if input.liability_account_id.trim().is_empty() {
        return Err("Choose the liability account.".into());
    }
    if input.interest_account_id.trim().is_empty() {
        return Err("Choose the interest expense account.".into());
    }
    if input.kind.trim() == "loan" {
        match &input.principal {
            Some(text) if instrument_positive_money(text) => {}
            _ => {
                return Err(
                    "Enter the loan principal greater than zero, with at most two decimal places."
                        .into(),
                );
            }
        }
        if input.bank_transaction_id.as_ref().is_none_or(|text| text.trim().is_empty())
            || input.bank_version.is_none_or(|version| version < 1)
        {
            return Err("Match the opening principal to its unmatched bank credit.".into());
        }
    }
    if let Some(text) = &input.principal
        && !instrument_positive_money(text)
    {
        return Err("Enter the principal greater than zero, with at most two decimal places.".into());
    }
    if input.kind.trim() == "lease"
        && [
            &input.right_of_use_account_id,
            &input.accumulated_account_id,
            &input.depreciation_account_id,
        ]
        .iter()
        .any(|value| value.as_ref().is_none_or(|text| text.trim().is_empty()))
    {
        return Err("Choose the right-of-use, accumulated depreciation and depreciation expense accounts for a lease.".into());
    }
    for value in [
        &input.right_of_use_account_id,
        &input.accumulated_account_id,
        &input.depreciation_account_id,
        &input.parent_id,
        &input.bank_transaction_id,
    ] {
        if let Some(text) = value
            && text.trim().is_empty()
        {
            return Err("Choose the required accounts and matches, or leave them unset.".into());
        }
    }
    if input.parent_version.is_some_and(|version| version < 1)
        || input.bank_version.is_some_and(|version| version < 1)
    {
        return Err("Refresh the instrument and bank evidence, then prepare it again.".into());
    }
    let mut seen: Vec<String> = Vec::new();
    for (code, value) in &input.dimensions {
        let code = code.trim();
        if code.is_empty() || value.trim().is_empty() {
            return Err("Each dimension needs a code and a value.".into());
        }
        if seen.iter().any(|known| known == code) {
            return Err("Each dimension code can appear once.".into());
        }
        seen.push(code.to_owned());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a preparation reason of at least 3 characters (at most 2,000).".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open activation period.".into());
    }
    Ok(())
}

pub fn instrument_prepare_body(input: &InstrumentPrepareInput) -> Result<String, String> {
    validate_instrument_prepare(input)?;
    let mut body = serde_json::json!({
        "kind": input.kind.trim(),
        "number": input.number.trim(),
        "name": input.name.trim(),
        "chartId": input.chart_id.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "startDate": input.start_date.trim(),
        "months": input.months,
        "annualRateBps": input.annual_rate_bps,
        "payment": input.payment.trim(),
        "bankAccountId": input.bank_account_id.trim(),
        "liabilityAccountId": input.liability_account_id.trim(),
        "interestAccountId": input.interest_account_id.trim(),
        "dimensions": input
            .dimensions
            .iter()
            .map(|(code, value)| (code.trim(), value.trim()))
            .collect::<std::collections::BTreeMap<&str, &str>>(),
        "reason": input.reason.trim(),
        "periodId": input.period_id.trim(),
    });
    if let Some(value) = &input.first_due_date {
        body["firstDueDate"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.principal {
        body["principal"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.right_of_use_account_id {
        body["rightOfUseAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.accumulated_account_id {
        body["accumulatedAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.depreciation_account_id {
        body["depreciationAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.parent_id {
        body["parentId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = input.parent_version {
        body["parentVersion"] = Value::from(value);
    }
    if let Some(value) = &input.bank_transaction_id {
        body["bankTransactionId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = input.bank_version {
        body["bankVersion"] = Value::from(value);
    }
    Ok(body.to_string())
}

pub fn validate_instrument_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the instrument, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a review reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_instrument_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_instrument_run(input: &InstrumentRunPrepareInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the instrument, then prepare the payment again.".into());
    }
    if !matches!(input.kind.trim(), "payment" | "payoff") {
        return Err("Choose a scheduled payment or a full payoff.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if input.bank_transaction_id.trim().is_empty() {
        return Err("Match the payment to an unmatched bank debit.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.bank_version) {
        return Err("Refresh the bank evidence, then prepare the payment again.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a payment reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_run_body(input: &InstrumentRunPrepareInput) -> Result<String, String> {
    validate_instrument_run(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "kind": input.kind.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "bankTransactionId": input.bank_transaction_id.trim(),
        "bankVersion": input.bank_version,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_instrument_reverse(input: &InstrumentReverseInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the payment, then reverse it again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open reversal period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a reversal reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_reverse_body(input: &InstrumentReverseInput) -> Result<String, String> {
    validate_instrument_reverse(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
    })
    .to_string())
}

pub fn instrument_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-prepare", nonce)
}

pub fn instrument_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-instrument-approve"
        } else {
            "finance-instrument-reject"
        },
        nonce,
    )
}

pub fn instrument_run_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-run-prepare", nonce)
}

pub fn instrument_run_decision_key(post: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if post {
            "finance-instrument-run-post"
        } else {
            "finance-instrument-run-reject"
        },
        nonce,
    )
}

pub fn instrument_reverse_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-run-reverse", nonce)
}

pub fn tax_month_ok(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && text[..4].bytes().all(|byte| byte.is_ascii_digit())
        && text[5..]
            .parse::<i64>()
            .is_ok_and(|value| (1..=12).contains(&value))
}

fn tax_profile_of(row: &Value) -> Option<TaxProfile> {
    Some(TaxProfile {
        statutory_chart_id: req_text(row, "statutory_chart_id")
            .filter(|value| !value.is_empty())?,
        effective_date: req_text(row, "effective_date")
            .filter(|value| valid_date(value))?,
    })
}

fn tax_candidate_of(row: &Value) -> Option<TaxCandidate> {
    let source_type = req_text(row, "source_type")?;
    if !matches!(
        source_type.as_str(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return None;
    }
    let document_number = req_text(row, "invoice_number")
        .or_else(|| req_text(row, "number"))
        .filter(|value| !value.is_empty())?;
    let document_date = req_text(row, "invoice_date")
        .or_else(|| req_text(row, "entry_date"))
        .or_else(|| req_text(row, "return_date"))
        .filter(|value| valid_date(value))?;
    Some(TaxCandidate {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        document_number,
        document_date,
        kind: req_text(row, "kind")?,
        subtotal_minor: req_minor(row, "subtotal_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        accounting_date: req_text(row, "accounting_date")
            .filter(|value| valid_date(value))?,
        party_name: req_text(row, "party_name")?,
        source_type,
    })
}

fn tax_evidence_of(row: &Value) -> Option<TaxEvidence> {
    let raw = req_text(row, "evidence_json")?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let facts = parsed.get("facts")?;
    Some(TaxEvidence {
        legal_basis: req_text(facts, "legalBasis")?,
        tax_point_evidence: req_text(facts, "taxPointEvidence")?,
        document_evidence: req_text(facts, "documentEvidence")?,
    })
}

fn tax_entry_of(row: &Value) -> Option<TaxEntry> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "prepared" | "approved" | "rejected") {
        return None;
    }
    let direction = req_text(row, "direction")?;
    if !matches!(direction.as_str(), "input" | "output") {
        return None;
    }
    let treatment = req_text(row, "treatment")?;
    if !matches!(
        treatment.as_str(),
        "standard" | "zero" | "exempt" | "disallowed" | "allocated"
    ) {
        return None;
    }
    let source_type = req_text(row, "source_type")?;
    if !matches!(
        source_type.as_str(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return None;
    }
    Some(TaxEntry {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        source_type,
        source_id: req_text(row, "source_id")?,
        source_version: req_minor(row, "source_version")
            .filter(|value| *value >= 1)?,
        direction,
        document_date: req_text(row, "document_date")
            .filter(|value| valid_date(value))?,
        accounting_date: req_text(row, "accounting_date")
            .filter(|value| valid_date(value))?,
        tax_point_date: req_text(row, "tax_point_date")
            .filter(|value| valid_date(value))?,
        claim_month: req_text(row, "claim_month")
            .filter(|value| tax_month_ok(value))?,
        document_reference: req_text(row, "document_reference")?,
        treatment,
        deductible_bps: req_minor(row, "deductible_bps")
            .filter(|value| (0..=10_000).contains(value))?,
        taxable_minor: req_minor(row, "taxable_minor")?,
        tax_minor: req_minor(row, "tax_minor")?,
        deductible_minor: req_minor(row, "deductible_minor")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        correction_id: opt_str(row, "correction_id").filter(|value| !value.is_empty()),
        replaces_entry_id: opt_str(row, "replaces_entry_id")
            .filter(|value| !value.is_empty()),
        original_entry_id: opt_str(row, "original_entry_id")
            .filter(|value| !value.is_empty()),
        evidence: tax_evidence_of(row)?,
    })
}

fn tax_correction_of(row: &Value) -> Option<TaxCorrection> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "prepared" | "approved" | "rejected") {
        return None;
    }
    Some(TaxCorrection {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        root_entry_id: req_text(row, "root_entry_id")?,
        family_source_id: req_text(row, "family_source_id")?,
        reason: req_text(row, "reason")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
    })
}

fn tax_package_of(row: &Value) -> Option<TaxPackage> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "prepared"
            | "reviewed"
            | "approved_for_export"
            | "exported"
            | "filed"
            | "paid"
            | "superseded"
    ) {
        return None;
    }
    let filing_kind = req_text(row, "filing_kind")?;
    if !matches!(filing_kind.as_str(), "original" | "additional") {
        return None;
    }
    let reason = opt_str(row, "evidence_json")
        .and_then(|raw| {
            if raw.is_empty() {
                return None;
            }
            serde_json::from_str::<Value>(&raw).ok()
        })
        .and_then(|parsed| req_text(&parsed, "reason"))
        .filter(|value| !value.is_empty());
    Some(TaxPackage {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        filing_kind,
        filing_month: opt_str(row, "filing_month")
            .filter(|value| tax_month_ok(value)),
        chart_id: opt_str(row, "chart_id").filter(|value| !value.is_empty()),
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        approved_by: opt_str(row, "approved_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        filing_reference: opt_str(row, "filing_reference")
            .filter(|value| !value.is_empty()),
        export_hash: opt_str(row, "export_hash").filter(|value| !value.is_empty()),
        original_package_id: opt_str(row, "original_package_id")
            .filter(|value| !value.is_empty()),
        reason,
    })
}

fn tax_result_facts_of(row: &Value) -> Option<TaxResultFacts> {
    Some(TaxResultFacts {
        output_vat_minor: req_minor(row, "outputVatMinor")?,
        input_vat_minor: req_minor(row, "inputVatMinor")?,
        deductible_input_minor: req_minor(row, "deductibleInputMinor")?,
        disallowed_input_minor: req_minor(row, "disallowedInputMinor")?,
        net_minor: req_minor(row, "netMinor")?,
        payable_minor: req_minor(row, "payableMinor")?,
        credit_minor: req_minor(row, "creditMinor")?,
    })
}

fn tax_reconciliation_of(row: &Value) -> Option<TaxReconciliation> {
    let rows_raw = row.get("rows")?.as_array()?;
    let mut rows = Vec::new();
    for item in rows_raw {
        rows.push(TaxReconciliationRow {
            account_id: req_text(item, "id")?,
            direction: req_text(item, "direction")?,
            code: req_text(item, "code")?,
            name: req_text(item, "name")?,
            ledger_minor: req_minor(item, "ledger_minor")?,
            register_minor: req_minor(item, "register_minor")?,
        });
    }
    Some(TaxReconciliation {
        rows,
        missing: req_minor(row, "missing").filter(|value| *value >= 0)?,
        pending_corrections: req_minor(row, "pendingCorrections")
            .filter(|value| *value >= 0)?,
        ready: row.get("ready")?.as_bool()?,
    })
}

fn tax_rows<T, F: Fn(&Value) -> Option<T>>(
    data: &Value,
    key: &str,
    parse: F,
) -> Option<Vec<T>> {
    let rows = data.get(key)?.as_array()?;
    rows.iter().map(&parse).collect()
}

fn tax_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
    chart_id: Option<&str>,
    filing_month: Option<&str>,
) -> Result<TaxWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax register".into());
    let reconciliation = match data.get("reconciliation") {
        None | Some(Value::Null) => None,
        Some(row) => Some(tax_reconciliation_of(row).ok_or_else(malformed)?),
    };
    let workspace = TaxWorkspace {
        chart_id: req_text(data, "chartId").ok_or_else(malformed)?,
        filing_month: req_text(data, "filingMonth")
            .filter(|value| tax_month_ok(value))
            .ok_or_else(malformed)?,
        profiles: tax_rows(data, "profiles", tax_profile_of).ok_or_else(malformed)?,
        entries: tax_rows(data, "entries", tax_entry_of).ok_or_else(malformed)?,
        candidates: tax_rows(data, "candidates", tax_candidate_of)
            .ok_or_else(malformed)?,
        packages: tax_rows(data, "packages", tax_package_of).ok_or_else(malformed)?,
        corrections: tax_rows(data, "corrections", tax_correction_of)
            .ok_or_else(malformed)?,
        reconciliation,
        access,
        viewer_id,
    };
    if chart_id.is_some_and(|want| workspace.chart_id != want)
        || filing_month.is_some_and(|want| workspace.filing_month != want)
    {
        return Err(malformed());
    }
    Ok(workspace)
}

fn trial_balance_row_of(row: &Value) -> Option<TrialBalanceRow> {
    let minor = |key: &str| -> Option<i64> {
        let text = req_text(row, key)?;
        let value: i64 = text.trim().parse().ok()?;
        (value >= -MAX_MINOR && value <= MAX_MINOR).then_some(value)
    };
    Some(TrialBalanceRow {
        code: req_text(row, "code")?.trim().to_owned(),
        name: req_text(row, "name")?,
        category: req_text(row, "category")?,
        debit_minor: minor("debit")?,
        credit_minor: minor("credit")?,
        balance_minor: minor("balance")?,
    })
    .filter(|parsed| !parsed.code.is_empty())
}

fn report_amount(row: &Value, key: &str) -> Option<String> {
    req_text(row, key).filter(|value| {
        !value.is_empty()
            && value
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == '-')
    })
}

fn financial_report_of(data: &Value, access: Access) -> Result<FinancialReport, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed financial report".into());
    let dates = data.get("dates").ok_or_else(malformed)?;
    let sheet = data.get("balanceSheet").ok_or_else(malformed)?;
    let loss = data.get("profitAndLoss").ok_or_else(malformed)?;
    let trial = data
        .get("trialBalance")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut trial_balance = Vec::with_capacity(trial.len());
    for row in trial {
        trial_balance.push(trial_balance_row_of(row).ok_or_else(malformed)?);
    }
    let date = |key: &str| -> Result<Option<String>, FinanceError> {
        match opt_str(dates, key) {
            Some(value) if value.is_empty() => Ok(None),
            Some(value) => Ok(Some(value)),
            None => Err(malformed()),
        }
    };
    Ok(FinancialReport {
        start_date: date("startDate")?,
        end_date: date("endDate")?,
        balance_sheet: ReportBalanceSheet {
            assets: report_amount(sheet, "assets").ok_or_else(malformed)?,
            liabilities: report_amount(sheet, "liabilities").ok_or_else(malformed)?,
            equity: report_amount(sheet, "equity").ok_or_else(malformed)?,
            recorded_equity: report_amount(sheet, "recordedEquity").ok_or_else(malformed)?,
            unclosed_profit: report_amount(sheet, "unclosedProfit").ok_or_else(malformed)?,
        },
        profit_and_loss: ReportProfitAndLoss {
            revenue: report_amount(loss, "revenue").ok_or_else(malformed)?,
            expenses: report_amount(loss, "expenses").ok_or_else(malformed)?,
            other_income: report_amount(loss, "otherIncome").ok_or_else(malformed)?,
            other_expenses: report_amount(loss, "otherExpenses").ok_or_else(malformed)?,
            net_profit: report_amount(loss, "netProfit").ok_or_else(malformed)?,
        },
        trial_balance,
        access,
    })
}

fn today_attention_of(row: &Value) -> Option<TodayAttention> {
    let count = req_minor(row, "count").filter(|value| *value >= 0)?;
    let amount_minor = match row.get("amountMinor") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_minor(row, "amountMinor")?),
    };
    let currency = match row.get("currency") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    let mut amounts = Vec::new();
    match row.get("amounts") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for amount in rows {
                amounts.push(TodayAmount {
                    currency: req_text(amount, "currency").filter(|value| !value.is_empty())?,
                    amount_minor: req_minor(amount, "amountMinor")?,
                });
            }
        }
        Some(_) => return None,
    }
    let tone = req_text(row, "tone")?;
    if !matches!(tone.as_str(), "urgent" | "attention" | "normal") {
        return None;
    }
    Some(TodayAttention {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        label: req_text(row, "label").filter(|value| !value.is_empty())?,
        description: req_text(row, "description")?,
        count,
        amount_minor,
        currency,
        amounts,
        href: req_text(row, "href").filter(|value| !value.is_empty())?,
        tone,
    })
}

fn today_of(data: &Value) -> Result<Today, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed finance today".into());
    let flag = |key: &str| {
        data.get(key)
            .and_then(Value::as_bool)
            .ok_or_else(malformed)
    };
    let currency = match data.get("currency") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return Err(malformed()),
    };
    let rows = data
        .get("attention")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut attention = Vec::with_capacity(rows.len());
    let mut total: i64 = 0;
    for row in rows {
        let item = today_attention_of(row).ok_or_else(malformed)?;
        total = total.checked_add(item.count).ok_or_else(malformed)?;
        attention.push(item);
    }
    let total_attention = req_minor(data, "totalAttention")
        .filter(|value| *value >= 0)
        .ok_or_else(malformed)?;
    if total_attention != total {
        return Err(malformed());
    }
    Ok(Today {
        can_approve: flag("canApprove")?,
        can_pay: flag("canPay")?,
        can_prepare: flag("canPrepare")?,
        currency,
        total_attention,
        attention,
    })
}

const FINANCE_TEAM_KINDS: [&str; 8] = [
    "invoice",
    "journal",
    "expense",
    "supplier_bill",
    "supplier_batch",
    "refund",
    "payroll",
    "finance_review",
];

fn today_team_item_of(row: &Value) -> Option<TodayTeamItem> {
    let queue = req_text(row, "queue")?;
    if !matches!(queue.as_str(), "todo" | "waiting" | "completed") {
        return None;
    }
    let can_act = match row.get("canAct") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return None,
    };
    let action_kind = match row.get("actionKind") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    let category = match row.get("category") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if matches!(value.as_str(), "operational" | "setup") => {
            Some(value.clone())
        }
        Some(_) => return None,
    };
    let setup_reason = match row.get("setupReason") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return None,
    };
    let source_id = match row.get("sourceId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    let mut relationships = Vec::new();
    match row.get("relationships") {
        Some(Value::Array(rows)) => {
            for relationship in rows {
                let relationship = relationship.as_str()?;
                if !matches!(
                    relationship,
                    "requested" | "assigned" | "approval" | "team"
                ) || relationships.contains(&relationship.to_owned())
                {
                    return None;
                }
                relationships.push(relationship.to_owned());
            }
        }
        _ => return None,
    }
    Some(TodayTeamItem {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        kind: req_text(row, "type").filter(|value| !value.is_empty())?,
        queue,
        can_act,
        action_kind,
        relationships,
        updated_at: req_minor(row, "updatedAt").filter(|value| *value >= 0)?,
        source_id,
        href: req_text(row, "href").filter(|value| !value.is_empty())?,
        category,
        setup_reason,
    })
}

fn today_team_of(body: &str, company: Option<&str>) -> Result<TodayTeam, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed finance today team".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let claimed = text_of(context, "companyId").ok_or_else(malformed)?;
    if company != Some(claimed) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    let data = root.get("data").filter(|value| value.is_object()).ok_or_else(malformed)?;
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut items = Vec::new();
    for row in rows {
        let item = today_team_item_of(row).ok_or_else(malformed)?;
        if FINANCE_TEAM_KINDS.contains(&item.kind.as_str())
            && item.queue != "completed"
            && (item.relationships.iter().any(|value| value == "team")
                || item.category.as_deref() == Some("setup"))
        {
            items.push(item);
        }
    }
    items.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| {
                format!(
                    "{}:{}:{}",
                    left.kind,
                    left.id,
                    left.action_kind.as_deref().unwrap_or("work")
                )
                .cmp(&format!(
                    "{}:{}:{}",
                    right.kind,
                    right.id,
                    right.action_kind.as_deref().unwrap_or("work")
                ))
            })
    });
    let mut seen = std::collections::HashSet::new();
    items.retain(|item| seen.insert(format!("{}:{}", item.kind, item.id)));
    let mut unavailable_sources = Vec::new();
    match data.get("unavailableSources") {
        Some(Value::Array(rows)) => {
            for source in rows {
                let source = source
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(malformed)?;
                unavailable_sources.push(source.to_owned());
            }
        }
        _ => return Err(malformed()),
    }
    Ok(TodayTeam {
        items,
        unavailable_sources,
    })
}

fn tax_entry_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxEntryDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax entry detail".into());
    let entry_row = data.get("entry").ok_or_else(malformed)?;
    let entry = tax_entry_of(entry_row).ok_or_else(malformed)?;
    if entry.id != id {
        return Err(malformed());
    }
    let history = tax_rows(data, "history", tax_entry_of).ok_or_else(malformed)?;
    let current_source_version = match data.get("currentSourceVersion") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .filter(|number| *number >= 1)
                .ok_or_else(malformed)?,
        ),
    };
    Ok(TaxEntryDetail {
        entry,
        history,
        current_id: opt_str(data, "currentId").filter(|value| !value.is_empty()),
        current_source_version,
        access,
        viewer_id,
    })
}

fn tax_correction_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxCorrectionDetail, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed tax correction detail".into());
    let correction = tax_correction_of(data.get("correction").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if correction.id != id {
        return Err(malformed());
    }
    let rows_raw = data
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut entries = Vec::new();
    for row in rows_raw {
        entries.push(TaxCorrectionEntry {
            previous: tax_entry_of(row.get("previous").ok_or_else(malformed)?)
                .ok_or_else(malformed)?,
            replacement: tax_entry_of(row.get("replacement").ok_or_else(malformed)?)
                .ok_or_else(malformed)?,
        });
    }
    Ok(TaxCorrectionDetail {
        correction,
        entries,
        access,
        viewer_id,
    })
}

fn tax_package_event_of(row: &Value) -> Option<TaxPackageEvent> {
    Some(TaxPackageEvent {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        action: req_text(row, "action")?,
        actor_id: req_text(row, "actor_id")?,
    })
}

fn tax_package_detail_of(
    data: &Value,
    id: &str,
    access: Access,
    viewer_id: Option<String>,
) -> Result<TaxPackageDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax package detail".into());
    let package = tax_package_of(data.get("package").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    if package.id != id {
        return Err(malformed());
    }
    let snapshot = data.get("snapshot").ok_or_else(malformed)?;
    let result = tax_result_facts_of(snapshot.get("result").ok_or_else(malformed)?)
        .ok_or_else(malformed)?;
    let register_raw = snapshot
        .get("register")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut register = Vec::new();
    for row in register_raw {
        register.push(tax_entry_of(row).ok_or_else(malformed)?);
    }
    Ok(TaxPackageDetail {
        package,
        result,
        register,
        events: tax_rows(data, "events", tax_package_event_of)
            .ok_or_else(malformed)?,
        current_register_matches: data
            .get("currentRegisterMatches")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        pending_corrections: req_minor(data, "pendingCorrections")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn prepared_tax_entry_of(data: &Value) -> Result<PreparedTaxEntry, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared tax entry".into());
    let prepared = PreparedTaxEntry {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        tax_minor: req_minor(data, "taxMinor").ok_or_else(malformed)?,
        deductible_minor: req_minor(data, "deductibleMinor").ok_or_else(malformed)?,
    };
    if prepared.status != "prepared" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_tax_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
) -> Result<DecidedTax, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax decision".into());
    let decided = DecidedTax {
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
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn prepared_tax_correction_of(
    data: &Value,
    want_status: &str,
    expected_version: i64,
) -> Result<PreparedTaxCorrection, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed tax correction result".into());
    let prepared = PreparedTaxCorrection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        entry_count: req_minor(data, "entryCount")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = if expected_version == 0 {
        1
    } else {
        expected_version.checked_add(1).ok_or_else(malformed)?
    };
    if prepared.status != want_status || prepared.version != wanted {
        return Err(malformed());
    }
    Ok(prepared)
}

fn prepared_tax_package_of(
    data: &Value,
) -> Result<PreparedTaxPackage, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared tax package".into());
    let prepared = PreparedTaxPackage {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        result: tax_result_facts_of(data.get("result").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
    };
    if prepared.status != "prepared" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn exported_tax_package_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ExportedTaxPackage, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed tax package export".into());
    let exported = ExportedTaxPackage {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        filename: req_text(data, "filename")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        content: req_text(data, "content").ok_or_else(malformed)?,
        export_hash: req_text(data, "exportHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if exported.id != id || exported.status != "exported" || exported.version != wanted {
        return Err(malformed());
    }
    Ok(exported)
}

fn tax_evidence_ok(text: &str) -> bool {
    (10..=4000).contains(&text.trim().encode_utf16().count())
}

fn tax_facts_ok(input: &TaxEntryPrepareInput) -> Result<(), String> {
    if !matches!(
        input.source_type.trim(),
        "invoice" | "commerce_return" | "billing_credit"
    ) {
        return Err("Choose the source document kind.".into());
    }
    if input.source_id.trim().is_empty()
        || input.source_id.trim().encode_utf16().count() > 128
    {
        return Err("Choose the source document.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.expected_source_version) {
        return Err("Refresh the source document, then prepare the entry again.".into());
    }
    if !valid_date(input.tax_point_date.trim()) {
        return Err("Choose a valid tax-point date.".into());
    }
    if !tax_month_ok(input.claim_month.trim()) {
        return Err("Enter the claim month as YYYY-MM.".into());
    }
    if !(1..=200).contains(&input.document_reference.trim().encode_utf16().count()) {
        return Err("Enter a document reference of at most 200 characters.".into());
    }
    if !matches!(
        input.treatment.trim(),
        "standard" | "zero" | "exempt" | "disallowed" | "allocated"
    ) {
        return Err("Choose the VAT treatment.".into());
    }
    if !(0..=10_000).contains(&input.deductible_bps) {
        return Err("Use an input VAT entitlement between 0 and 10,000 basis points.".into());
    }
    if !tax_evidence_ok(&input.legal_basis) {
        return Err("Give the applicable tax rules and legal sources (at least 10 characters).".into());
    }
    if !tax_evidence_ok(&input.tax_point_evidence) {
        return Err("Give the tax-point facts and evidence (at least 10 characters).".into());
    }
    if !tax_evidence_ok(&input.document_evidence) {
        return Err("Give the supplier document evidence (at least 10 characters).".into());
    }
    Ok(())
}

pub fn validate_tax_entry(input: &TaxEntryPrepareInput) -> Result<(), String> {
    tax_facts_ok(input)
}

pub fn tax_entry_body(input: &TaxEntryPrepareInput) -> Result<String, String> {
    validate_tax_entry(input)?;
    Ok(serde_json::json!({
        "sourceType": input.source_type.trim(),
        "sourceId": input.source_id.trim(),
        "expectedSourceVersion": input.expected_source_version,
        "taxPointDate": input.tax_point_date.trim(),
        "claimMonth": input.claim_month.trim(),
        "documentReference": input.document_reference.trim(),
        "treatment": input.treatment.trim(),
        "deductibleBps": input.deductible_bps,
        "legalBasis": input.legal_basis.trim(),
        "taxPointEvidence": input.tax_point_evidence.trim(),
        "documentEvidence": input.document_evidence.trim(),
    })
    .to_string())
}

pub fn validate_tax_review(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the record, then review it again.".into());
    }
    if !tax_evidence_ok(reason) {
        return Err("Give review evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(())
}

pub fn tax_review_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_tax_review(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_tax_correction(input: &TaxCorrectionPrepareInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_entry_version) {
        return Err("Refresh the tax entry, then prepare the correction again.".into());
    }
    let probe = TaxEntryPrepareInput {
        source_type: "invoice".to_owned(),
        source_id: "source".to_owned(),
        expected_source_version: input.expected_source_version,
        tax_point_date: input.tax_point_date.clone(),
        claim_month: input.claim_month.clone(),
        document_reference: input.document_reference.clone(),
        treatment: input.treatment.clone(),
        deductible_bps: input.deductible_bps,
        legal_basis: input.legal_basis.clone(),
        tax_point_evidence: input.tax_point_evidence.clone(),
        document_evidence: input.document_evidence.clone(),
    };
    tax_facts_ok(&probe)?;
    if !tax_evidence_ok(&input.reason) {
        return Err("Give the correction reason (at least 10 characters).".into());
    }
    Ok(())
}

pub fn tax_correction_body(
    input: &TaxCorrectionPrepareInput,
) -> Result<String, String> {
    validate_tax_correction(input)?;
    Ok(serde_json::json!({
        "expectedEntryVersion": input.expected_entry_version,
        "expectedSourceVersion": input.expected_source_version,
        "taxPointDate": input.tax_point_date.trim(),
        "claimMonth": input.claim_month.trim(),
        "documentReference": input.document_reference.trim(),
        "treatment": input.treatment.trim(),
        "deductibleBps": input.deductible_bps,
        "legalBasis": input.legal_basis.trim(),
        "taxPointEvidence": input.tax_point_evidence.trim(),
        "documentEvidence": input.document_evidence.trim(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_tax_package(input: &TaxPackagePrepareInput) -> Result<(), String> {
    if input.chart_id.trim().is_empty() {
        return Err("Choose the statutory chart.".into());
    }
    if !tax_month_ok(input.filing_month.trim()) {
        return Err("Enter the filing month as YYYY-MM.".into());
    }
    if !matches!(input.filing_kind.trim(), "original" | "additional") {
        return Err("Choose the filing kind.".into());
    }
    if let Some(value) = &input.original_package_id
        && value.trim().is_empty()
    {
        return Err("Choose the filed original package, or leave it unset.".into());
    }
    if !tax_evidence_ok(&input.reason) {
        return Err("Give preparation evidence of at least 10 characters (at most 4,000).".into());
    }
    Ok(())
}

pub fn tax_package_body(input: &TaxPackagePrepareInput) -> Result<String, String> {
    validate_tax_package(input)?;
    let mut body = serde_json::json!({
        "chartId": input.chart_id.trim(),
        "filingMonth": input.filing_month.trim(),
        "filingKind": input.filing_kind.trim(),
        "reason": input.reason.trim(),
    });
    if let Some(value) = &input.original_package_id {
        body["originalPackageId"] = Value::String(value.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_tax_filing(input: &TaxFilingInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the package, then record the filing again.".into());
    }
    if !tax_evidence_ok(&input.reason) {
        return Err("Give filing evidence of at least 10 characters (at most 4,000).".into());
    }
    if !(1..=200).contains(&input.filing_reference.trim().encode_utf16().count()) {
        return Err("Enter a filing reference of at most 200 characters.".into());
    }
    if !valid_date(input.filed_date.trim()) {
        return Err("Choose a valid filed date.".into());
    }
    if !tax_evidence_ok(&input.receipt_evidence) {
        return Err("Give the filing receipt evidence (at least 10 characters).".into());
    }
    Ok(())
}

pub fn tax_filing_body(input: &TaxFilingInput) -> Result<String, String> {
    validate_tax_filing(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "filingReference": input.filing_reference.trim(),
        "filedDate": input.filed_date.trim(),
        "receiptEvidence": input.receipt_evidence.trim(),
    })
    .to_string())
}

pub fn tax_entry_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-tax-entry-prepare", nonce)
}

pub fn tax_entry_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-tax-entry-approve"
        } else {
            "finance-tax-entry-reject"
        },
        nonce,
    )
}

pub fn tax_correction_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-correction-prepare", nonce)
}

pub fn tax_correction_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-vat-correction-approve"
        } else {
            "finance-vat-correction-reject"
        },
        nonce,
    )
}

pub fn tax_package_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-prepare", nonce)
}

pub fn tax_package_approve_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-approve", nonce)
}

pub fn tax_package_export_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-export", nonce)
}

pub fn tax_package_supersede_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-supersede", nonce)
}

pub fn tax_package_file_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-vat-package-file", nonce)
}

fn collection_invoice_of(row: &Value) -> Option<CollectionInvoice> {
    Some(CollectionInvoice {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_number: req_text(row, "invoice_number")?,
        due_date: req_text(row, "due_date").filter(|value| valid_date(value))?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        outstanding_minor: req_minor(row, "outstanding_minor")
            .filter(|value| *value > 0)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        party_name: req_text(row, "party_name")?,
    })
}

fn collection_case_of(row: &Value) -> Option<CollectionCase> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "approved" | "test_delivered" | "cancelled" | "superseded"
    ) {
        return None;
    }
    let current = req_minor(row, "current_invoice_version")
        .filter(|value| *value >= 1)
        .or_else(|| req_minor(row, "invoice_version"))?;
    let is_current = match row.get("is_current") {
        None | Some(Value::Null) => true,
        Some(value) => match value.as_i64() {
            Some(0) => false,
            Some(1) => true,
            _ => return None,
        },
    };
    Some(CollectionCase {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        invoice_id: req_text(row, "invoice_id")?,
        invoice_version: req_minor(row, "invoice_version")
            .filter(|value| *value >= 1)?,
        current_invoice_version: current,
        as_of_date: req_text(row, "as_of_date").filter(|value| valid_date(value))?,
        stage: req_text(row, "stage")?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value > 0)?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        message: req_text(row, "message")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        parent_case_id: opt_str(row, "parent_case_id")
            .filter(|value| !value.is_empty()),
        revision_number: match row.get("revision_number") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 1)?),
        },
        revision_reason: opt_str(row, "revision_reason")
            .filter(|value| !value.is_empty()),
        is_current,
    })
}

fn collection_page_of(row: &Value) -> Option<CollectionPage> {
    Some(CollectionPage {
        next_cursor: opt_str(row, "nextCursor").filter(|value| !value.is_empty()),
        previous_cursor: opt_str(row, "previousCursor")
            .filter(|value| !value.is_empty()),
    })
}

fn collection_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<CollectionWorkspace, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed collection workspace".into());
    let pages = data.get("pages").ok_or_else(malformed)?;
    Ok(CollectionWorkspace {
        as_of: req_text(data, "asOf")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        invoices: tax_rows(data, "invoices", collection_invoice_of)
            .ok_or_else(malformed)?,
        cases: tax_rows(data, "cases", collection_case_of).ok_or_else(malformed)?,
        invoice_page: collection_page_of(pages.get("invoices").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        case_page: collection_page_of(pages.get("cases").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn signed_money_ok(text: &str) -> bool {
    let trimmed = text.trim();
    let unsigned = trimmed.strip_prefix('-').unwrap_or(trimmed);
    instrument_money_minor(unsigned).is_some()
}

fn cash_forecast_of(
    data: &Value,
    access: Access,
    chart_id: &str,
    as_of: Option<&str>,
) -> Result<CashForecast, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed cash forecast".into());
    let rows_raw = data
        .get("months")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut months = Vec::new();
    for row in rows_raw {
        let ids_raw = row
            .get("invoiceIds")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let mut invoice_ids = Vec::new();
        for id in ids_raw {
            invoice_ids.push(
                id.as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or_else(malformed)?
                    .to_owned(),
            );
        }
        months.push(CashForecastMonth {
            month: req_text(row, "month")
                .filter(|value| tax_month_ok(value))
                .ok_or_else(malformed)?,
            movement: req_text(row, "movement")
                .filter(|value| signed_money_ok(value))
                .ok_or_else(malformed)?,
            closing: req_text(row, "closing")
                .filter(|value| signed_money_ok(value))
                .ok_or_else(malformed)?,
            invoice_ids,
        });
    }
    let forecast = CashForecast {
        chart_id: req_text(data, "chartId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        as_of: req_text(data, "asOf")
            .filter(|value| valid_date(value))
            .ok_or_else(malformed)?,
        currency: req_text(data, "currency")
            .filter(|value| value.chars().count() == 3)
            .ok_or_else(malformed)?,
        opening: req_text(data, "opening")
            .filter(|value| signed_money_ok(value))
            .ok_or_else(malformed)?,
        basis: req_text(data, "basis").ok_or_else(malformed)?,
        months,
        access,
    };
    if forecast.chart_id != chart_id
        || as_of.is_some_and(|want| forecast.as_of != want.trim())
    {
        return Err(malformed());
    }
    Ok(forecast)
}

fn prepared_collection_of(data: &Value) -> Result<PreparedCollection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared collection".into());
    let prepared = PreparedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        message: req_text(data, "message").ok_or_else(malformed)?,
        stage: req_text(data, "stage").ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn revised_collection_of(
    data: &Value,
    parent_id: &str,
) -> Result<RevisedCollection, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed revised collection".into());
    let revised = RevisedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        root_id: req_text(data, "rootId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        parent_id: req_text(data, "parentId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        revision: req_minor(data, "revision")
            .filter(|value| *value >= 2)
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        message: req_text(data, "message").ok_or_else(malformed)?,
        stage: req_text(data, "stage").ok_or_else(malformed)?,
    };
    if revised.parent_id != parent_id
        || revised.status != "draft"
        || revised.version != 1
        || revised.id == parent_id
    {
        return Err(malformed());
    }
    Ok(revised)
}

fn decided_collection_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedCollection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed collection decision".into());
    let decided = DecidedCollection {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        adapter: opt_str(data, "adapter").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = match action {
        "approve" => "approved",
        "cancel" => "cancelled",
        _ => "test_delivered",
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn collection_message_ok(text: &Option<String>) -> bool {
    text.as_ref()
        .is_none_or(|value| (3..=4000).contains(&value.trim().encode_utf16().count()))
}

pub fn validate_collection_prepare(input: &CollectionPrepareInput) -> Result<(), String> {
    if input.invoice_id.trim().is_empty() {
        return Err("Choose the overdue invoice.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the invoice, then prepare the case again.".into());
    }
    if !valid_date(input.as_of.trim()) {
        return Err("Choose a valid as-of date.".into());
    }
    if !collection_message_ok(&input.message) {
        return Err("Give a message of at least 3 characters (at most 4,000), or leave it blank.".into());
    }
    Ok(())
}

pub fn collection_prepare_body(input: &CollectionPrepareInput) -> Result<String, String> {
    validate_collection_prepare(input)?;
    let mut body = serde_json::json!({
        "invoiceId": input.invoice_id.trim(),
        "expectedVersion": input.expected_version,
        "asOf": input.as_of.trim(),
    });
    if let Some(message) = &input.message {
        body["message"] = Value::String(message.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_collection_revise(input: &CollectionReviseInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version)
        || !(1..=9_007_199_254_740_990).contains(&input.expected_invoice_version)
    {
        return Err("Refresh the case and invoice, then revise it again.".into());
    }
    if !valid_date(input.as_of.trim()) {
        return Err("Choose a valid as-of date.".into());
    }
    if !collection_message_ok(&input.message) {
        return Err("Give a message of at least 3 characters (at most 4,000), or leave it blank.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a revision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn collection_revise_body(input: &CollectionReviseInput) -> Result<String, String> {
    validate_collection_revise(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "expectedInvoiceVersion": input.expected_invoice_version,
        "asOf": input.as_of.trim(),
        "reason": input.reason.trim(),
    });
    if let Some(message) = &input.message {
        body["message"] = Value::String(message.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_collection_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the collection case, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn collection_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_collection_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn collection_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-collection-prepare", nonce)
}

pub fn collection_revise_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-collection-revise", nonce)
}

pub fn collection_decision_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "approve" => fixed_nonce_key("finance-collection-approve", nonce),
        "cancel" => fixed_nonce_key("finance-collection-cancel", nonce),
        "test-deliver" => fixed_nonce_key("finance-collection-test-deliver", nonce),
        _ => None,
    }
}

fn bank_csv_mapping_of(row: &Value) -> Option<BankCsvMapping> {
    Some(BankCsvMapping {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
    })
}

fn bank_automation_txn_of(row: &Value) -> Option<BankAutomationTxn> {
    Some(BankAutomationTxn {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        external_id: req_text(row, "external_id")?,
        description: opt_str(row, "description")?,
        transaction_date: req_text(row, "transaction_date")
            .filter(|value| valid_date(value))?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
    })
}

fn bank_cash_line_of(row: &Value) -> Option<BankCashLine> {
    Some(BankCashLine {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        description: opt_str(row, "description")?,
        debit_minor: req_minor(row, "debit_minor").filter(|value| *value >= 0)?,
        credit_minor: req_minor(row, "credit_minor").filter(|value| *value >= 0)?,
        journal_id: req_text(row, "journal_id")
            .filter(|value| !value.is_empty())?,
        journal_number: req_text(row, "journal_number")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
    })
}

fn bank_match_suggestion_of(row: &Value) -> Option<BankMatchSuggestion> {
    let confidence = req_text(row, "confidence")?;
    if !matches!(confidence.as_str(), "amount_date" | "same_day_total" | "needs_review") {
        return None;
    }
    let texts = |key: &str| -> Option<Vec<String>> {
        let items = row.get(key)?.as_array()?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(item.as_str().filter(|value| !value.is_empty())?.to_owned());
        }
        Some(out)
    };
    Some(BankMatchSuggestion {
        bank_transaction_ids: texts("bankTransactionIds")?,
        journal_line_ids: texts("journalLineIds")?,
        confidence,
        amount: req_text(row, "amount").filter(|value| signed_money_ok(value))?,
    })
}

fn bank_match_group_of(row: &Value) -> Option<BankMatchGroup> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "proposed" | "matched" | "reversed" | "rejected") {
        return None;
    }
    let explanation_text = req_text(row, "explanation_json")?;
    let explanation: Value = serde_json::from_str(&explanation_text).ok()?;
    let reason = explanation
        .get("input")
        .and_then(|input| input.get("reason"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let source = explanation.get("source");
    let banks = match source.and_then(|value| value.get("banks")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(BankMatchGroupBank {
                    id: req_text(item, "id").filter(|value| !value.is_empty())?,
                    external_id: req_text(item, "external_id")?,
                    transaction_date: req_text(item, "transaction_date")
                        .filter(|value| valid_date(value))?,
                    amount_minor: req_minor(item, "amount_minor")?,
                    currency: req_text(item, "currency")
                        .filter(|value| value.chars().count() == 3)?,
                });
            }
            out
        }
        Some(_) => return None,
    };
    let lines = match source.and_then(|value| value.get("lines")) {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(BankMatchGroupLine {
                    id: req_text(item, "id").filter(|value| !value.is_empty())?,
                    journal_id: req_text(item, "journal_id")
                        .filter(|value| !value.is_empty())?,
                    entry_date: req_text(item, "entry_date")
                        .filter(|value| valid_date(value))?,
                    debit_minor: req_minor(item, "debit_minor")
                        .filter(|value| *value >= 0)?,
                    credit_minor: req_minor(item, "credit_minor")
                        .filter(|value| *value >= 0)?,
                });
            }
            out
        }
        Some(_) => return None,
    };
    Some(BankMatchGroup {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        proposed_by: req_text(row, "proposed_by")
            .filter(|value| !value.is_empty())?,
        reason,
        banks,
        lines,
    })
}

fn bank_automation_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<BankAutomationWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed bank automation workspace".into());
    let pages = data.get("pages").ok_or_else(malformed)?;
    Ok(BankAutomationWorkspace {
        mappings: tax_rows(data, "mappings", bank_csv_mapping_of).ok_or_else(malformed)?,
        groups: tax_rows(data, "groups", bank_match_group_of).ok_or_else(malformed)?,
        suggestions: tax_rows(data, "suggestions", bank_match_suggestion_of)
            .ok_or_else(malformed)?,
        rows: tax_rows(data, "rows", bank_automation_txn_of).ok_or_else(malformed)?,
        targets: tax_rows(data, "targets", bank_cash_line_of).ok_or_else(malformed)?,
        suggestion_targets: tax_rows(data, "suggestionTargets", bank_cash_line_of)
            .ok_or_else(malformed)?,
        bank_page: collection_page_of(pages.get("bank").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        cash_page: collection_page_of(pages.get("cash").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        group_page: collection_page_of(pages.get("groups").ok_or_else(malformed)?)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn created_bank_csv_mapping_of(data: &Value) -> Result<CreatedBankCsvMapping, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created bank CSV mapping".into());
    Ok(CreatedBankCsvMapping {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    })
}

fn imported_bank_csv_of(data: &Value) -> Result<ImportedBankCsv, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed imported bank CSV".into());
    let imported = ImportedBankCsv {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        rows: req_minor(data, "rows")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        imported: req_minor(data, "imported")
            .filter(|value| *value >= 0)
            .ok_or_else(malformed)?,
        opening_minor: req_minor(data, "openingMinor").ok_or_else(malformed)?,
        closing_minor: req_minor(data, "closingMinor").ok_or_else(malformed)?,
        file_hash: req_text(data, "fileHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    if imported.status != "imported" || imported.imported > imported.rows {
        return Err(malformed());
    }
    Ok(imported)
}

fn proposed_bank_match_group_of(data: &Value) -> Result<ProposedBankMatchGroup, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed proposed bank match group".into());
    let proposed = ProposedBankMatchGroup {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    if proposed.status != "proposed" {
        return Err(malformed());
    }
    Ok(proposed)
}

fn decided_bank_match_group_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedBankMatchGroup, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed bank match decision".into());
    let decided = DecidedBankMatchGroup {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = match action {
        "confirm" => "matched",
        "reverse" => "reversed",
        _ => "rejected",
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn validate_bank_csv_mapping(input: &BankCsvMappingInput) -> Result<(), String> {
    if !(1..=160).contains(&utf16_len(input.name.trim())) {
        return Err("Give the mapping a name of at most 160 characters.".into());
    }
    if input.external_id.trim().is_empty()
        || input.transaction_date.trim().is_empty()
        || input.amount.trim().is_empty()
    {
        return Err("Name the reference, date and amount columns.".into());
    }
    match input.date_format.as_deref() {
        None | Some("YYYY-MM-DD") | Some("DD/MM/YYYY") => Ok(()),
        Some(_) => Err("Choose a supported date format.".into()),
    }
}

pub fn bank_csv_mapping_body(input: &BankCsvMappingInput) -> Result<String, String> {
    validate_bank_csv_mapping(input)?;
    let mut columns = serde_json::json!({
        "externalId": input.external_id.trim(),
        "transactionDate": input.transaction_date.trim(),
        "amount": input.amount.trim(),
    });
    if let Some(text) = &input.description {
        if !text.trim().is_empty() {
            columns["description"] = Value::String(text.trim().to_owned());
        }
    }
    if let Some(text) = &input.currency {
        if !text.trim().is_empty() {
            columns["currency"] = Value::String(text.trim().to_owned());
        }
    }
    let mut body = serde_json::json!({
        "name": input.name.trim(),
        "columns": columns,
    });
    if let Some(format) = &input.date_format {
        body["dateFormat"] = Value::String(format.trim().to_owned());
    }
    Ok(body.to_string())
}

pub fn validate_bank_csv_import(input: &BankCsvImportInput) -> Result<(), String> {
    if input.mapping_id.trim().is_empty() {
        return Err("Choose a saved mapping.".into());
    }
    if input.bank_account_id.trim().is_empty() {
        return Err("Choose a bank account.".into());
    }
    if !(1..=100).contains(&utf16_len(input.statement_number.trim())) {
        return Err("Give the statement a reference of at most 100 characters.".into());
    }
    if !valid_date(input.statement_date.trim()) {
        return Err("Choose a valid statement date.".into());
    }
    if !signed_money_ok(&input.opening) || !signed_money_ok(&input.closing) {
        return Err("Opening and closing balances must be amounts.".into());
    }
    if input.csv.trim().is_empty() || utf16_len(&input.csv) > 5_000_000 {
        return Err("Paste the CSV text, at most 5,000,000 characters.".into());
    }
    Ok(())
}

pub fn bank_csv_import_body(input: &BankCsvImportInput) -> Result<String, String> {
    validate_bank_csv_import(input)?;
    Ok(serde_json::json!({
        "mappingId": input.mapping_id.trim(),
        "bankAccountId": input.bank_account_id.trim(),
        "statementNumber": input.statement_number.trim(),
        "statementDate": input.statement_date.trim(),
        "opening": input.opening.trim(),
        "closing": input.closing.trim(),
        "csv": input.csv.clone(),
    })
    .to_string())
}

fn bank_match_ids_ok(ids: &[String]) -> bool {
    (1..=100).contains(&ids.len())
        && ids.iter().all(|id| !id.trim().is_empty())
        && ids.iter().collect::<std::collections::BTreeSet<_>>().len() == ids.len()
}

pub fn validate_bank_match_group(input: &BankMatchGroupInput) -> Result<(), String> {
    if !bank_match_ids_ok(&input.bank_transaction_ids) {
        return Err("Choose at least one bank movement, without duplicates.".into());
    }
    if !bank_match_ids_ok(&input.journal_line_ids) {
        return Err("Choose at least one posted cash line, without duplicates.".into());
    }
    if !(3..=2000).contains(&utf16_len(input.reason.trim())) {
        return Err("Give evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn bank_match_group_body(input: &BankMatchGroupInput) -> Result<String, String> {
    validate_bank_match_group(input)?;
    Ok(serde_json::json!({
        "bankTransactionIds": input.bank_transaction_ids,
        "journalLineIds": input.journal_line_ids,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_bank_match_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the match group, then review it again.".into());
    }
    if !(3..=2000).contains(&utf16_len(reason.trim())) {
        return Err("Give a review reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn bank_match_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_bank_match_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn bank_csv_mapping_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-csv-mapping", nonce)
}

pub fn bank_csv_import_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-csv-import", nonce)
}

pub fn bank_match_propose_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-bank-match-propose", nonce)
}

pub fn bank_match_decide_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "confirm" => fixed_nonce_key("finance-bank-match-confirm", nonce),
        "reverse" => fixed_nonce_key("finance-bank-match-reverse", nonce),
        "reject" => fixed_nonce_key("finance-bank-match-reject", nonce),
        _ => None,
    }
}

fn business_contract_of(row: &Value) -> Option<BusinessContract> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "active" | "rejected" | "cancelled" | "superseded") {
        return None;
    }
    let content_json = req_text(row, "content_json")?;
    let content: Value = serde_json::from_str(&content_json).ok()?;
    let currency = req_text(&content, "currency")
        .filter(|value| value.chars().count() == 3)?;
    let cycle = req_text(&content, "cycle")?;
    if !matches!(cycle.as_str(), "monthly" | "once" | "usage") {
        return None;
    }
    Some(BusinessContract {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        root_id: req_text(row, "root_id")?,
        parent_id: opt_str(row, "parent_id").filter(|value| !value.is_empty()),
        number: req_text(row, "number")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chart_id")?,
        party_id: req_text(row, "party_id")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        content_json,
        currency,
        cycle,
        source_hash: req_text(row, "source_hash")?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        reason: req_text(row, "reason")?,
    })
}

fn business_bill_of(row: &Value) -> Option<BusinessBill> {
    let result_raw = req_text(row, "result_json")?;
    let result: Value = serde_json::from_str(&result_raw).ok()?;
    let input_raw = req_text(row, "input_json")?;
    let input: Value = serde_json::from_str(&input_raw).ok()?;
    let prior_month = match input.get("month") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| tax_month_ok(text))?
                .to_owned(),
        ),
    };
    let prior_usage_units = match input.get("usageUnits") {
        None | Some(Value::Null) => 0,
        Some(value) => value.as_i64().filter(|number| *number >= 0)?,
    };
    let is_current = match row.get("is_current") {
        None | Some(Value::Null) => true,
        Some(value) => match value.as_i64() {
            Some(0) => false,
            Some(1) => true,
            _ => return None,
        },
    };
    Some(BusinessBill {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        contract_id: req_text(row, "contract_id")?,
        root_id: req_text(row, "root_id")?,
        contract_version: req_minor(row, "contract_version").filter(|value| *value >= 1)?,
        billing_key: req_text(row, "billing_key")?,
        service_from: req_text(row, "service_from").filter(|value| valid_date(value))?,
        service_to: req_text(row, "service_to").filter(|value| valid_date(value))?,
        invoice_id: opt_str(row, "invoice_id").filter(|value| !value.is_empty()),
        invoice_number: opt_str(row, "invoice_number").filter(|value| !value.is_empty()),
        invoice_status: opt_str(row, "invoice_status").filter(|value| !value.is_empty()),
        current_invoice_version: match row.get("current_invoice_version") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 1)?),
        },
        source_hash: req_text(row, "source_hash")?,
        subtotal: req_text(&result, "subtotal")
            .filter(|value| instrument_money_minor(value).is_some())?,
        tax: req_text(&result, "tax")
            .filter(|value| instrument_money_minor(value).is_some())?,
        total: req_text(&result, "total")
            .filter(|value| instrument_money_minor(value).is_some())?,
        is_current,
        parent_run_id: opt_str(row, "parent_run_id").filter(|value| !value.is_empty()),
        bill_edition: match row.get("bill_edition") {
            None | Some(Value::Null) => 1,
            Some(value) => value.as_i64().filter(|number| *number >= 1)?,
        },
        revision_reason: opt_str(row, "revision_reason").filter(|value| !value.is_empty()),
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        created_by: req_text(row, "created_by")?,
        no_charge_status: opt_str(row, "no_charge_status").filter(|value| !value.is_empty()),
        prior_month,
        prior_invoice_date: req_text(&input, "invoiceDate").filter(|value| valid_date(value))?,
        prior_due_date: req_text(&input, "dueDate").filter(|value| valid_date(value))?,
        prior_usage_units,
        prior_usage_evidence: opt_str(&input, "usageEvidence").unwrap_or_default(),
    })
}

fn business_recognition_of(row: &Value) -> Option<BusinessRecognition> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "posted" | "rejected" | "reversed") {
        return None;
    }
    Some(BusinessRecognition {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        billing_run_id: req_text(row, "billing_run_id")?,
        item_key: req_text(row, "item_key")?,
        due_date: req_text(row, "due_date").filter(|value| valid_date(value))?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
        period_id: req_text(row, "period_id")?,
        amount_minor: req_minor(row, "amount_minor").filter(|value| *value > 0)?,
        account_id: req_text(row, "account_id")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        reason: req_text(row, "reason")?,
    })
}

fn contract_account_of(row: &Value) -> Option<ContractAccount> {
    Some(ContractAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id")?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        category: req_text(row, "category")?,
        currency: req_text(row, "currency")?,
        control_kind: opt_str(row, "control_kind").filter(|value| !value.is_empty()),
    })
}

fn contract_party_of(row: &Value) -> Option<ContractParty> {
    Some(ContractParty {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        currency: req_text(row, "currency").filter(|value| value.chars().count() == 3)?,
    })
}

fn contract_chart_of(row: &Value) -> Option<ContractChart> {
    Some(ContractChart {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        base_currency: req_text(row, "base_currency")
            .filter(|value| value.chars().count() == 3)?,
    })
}

fn contract_period_of(row: &Value) -> Option<ContractPeriod> {
    Some(ContractPeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
    })
}

fn contract_correction_of(row: &Value) -> Option<ContractCorrection> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "posted" | "rejected") {
        return None;
    }
    let minor_opt = |key: &str| -> Option<Option<i64>> {
        match row.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => value.as_i64().filter(|number| *number >= 0).map(Some),
        }
    };
    Some(ContractCorrection {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        billing_run_id: opt_str(row, "billing_run_id").filter(|value| !value.is_empty()),
        number: req_text(row, "number")?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
        period_id: req_text(row, "period_id")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        reason: req_text(row, "reason")?,
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
        credit_journal_id: opt_str(row, "credit_journal_id").filter(|value| !value.is_empty()),
        replacement_bill_id: opt_str(row, "replacement_bill_id").filter(|value| !value.is_empty()),
        credited_minor: minor_opt("credited_minor")?,
        refund_minor: minor_opt("refund_minor")?,
    })
}

fn business_contract_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<BusinessContractWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed business contract workspace".into());
    Ok(BusinessContractWorkspace {
        contracts: tax_rows(data, "contracts", business_contract_of).ok_or_else(malformed)?,
        bills: tax_rows(data, "bills", business_bill_of).ok_or_else(malformed)?,
        recognitions: tax_rows(data, "recognitions", business_recognition_of)
            .ok_or_else(malformed)?,
        accounts: tax_rows(data, "accounts", contract_account_of).ok_or_else(malformed)?,
        parties: tax_rows(data, "parties", contract_party_of).ok_or_else(malformed)?,
        charts: tax_rows(data, "charts", contract_chart_of).ok_or_else(malformed)?,
        periods: tax_rows(data, "periods", contract_period_of).ok_or_else(malformed)?,
        corrections: tax_rows(data, "corrections", contract_correction_of)
            .ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn prepared_business_contract_of(data: &Value) -> Result<PreparedBusinessContract, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared business contract".into());
    let prepared = PreparedBusinessContract {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
        edition: req_minor(data, "edition").filter(|value| *value >= 1).ok_or_else(malformed)?,
        source_hash: req_text(data, "sourceHash").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
    };
    if prepared.status != "draft" {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_business_contract_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedBusinessContract, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed business contract decision".into());
    let decided = DecidedBusinessContract {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = match action {
        "approve" => "active",
        "reject" => "rejected",
        _ => "cancelled",
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn prepared_business_bill_of(data: &Value, contract_id: &str) -> Result<PreparedBusinessBill, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared business bill".into());
    let result = data.get("result").ok_or_else(malformed)?;
    let bill = PreparedBusinessBill {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        invoice_id: opt_str(data, "invoiceId").filter(|value| !value.is_empty()),
        source_hash: req_text(data, "sourceHash").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        service_from: req_text(result, "serviceFrom").filter(|value| valid_date(value)).ok_or_else(malformed)?,
        service_to: req_text(result, "serviceTo").filter(|value| valid_date(value)).ok_or_else(malformed)?,
        subtotal: req_text(result, "subtotal").filter(|value| instrument_money_minor(value).is_some()).ok_or_else(malformed)?,
        tax: req_text(result, "tax").filter(|value| instrument_money_minor(value).is_some()).ok_or_else(malformed)?,
        total: req_text(result, "total").filter(|value| instrument_money_minor(value).is_some()).ok_or_else(malformed)?,
    };
    let _ = contract_id;
    Ok(bill)
}

fn long_text_ok(text: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&text.trim().encode_utf16().count())
}

pub fn validate_business_contract_prepare(input: &BusinessContractPrepareInput) -> Result<(), String> {
    if input.chart_id.trim().is_empty() || input.party_id.trim().is_empty() {
        return Err("Choose a chart and customer.".into());
    }
    if input.number.trim().is_empty() || input.name.trim().is_empty() {
        return Err("Give the contract number and service name.".into());
    }
    if input.currency.trim().chars().count() != 3 {
        return Err("Contract currency must be a three-letter code.".into());
    }
    if !valid_date(input.start_date.trim()) || !valid_date(input.end_date.trim()) {
        return Err("Choose valid service start and end dates.".into());
    }
    if input.end_date.trim() < input.start_date.trim() {
        return Err("Service end must not be before service start.".into());
    }
    if let Some(expected) = input.expected_version {
        if !(1..=9_007_199_254_740_990).contains(&expected) {
            return Err("Refresh the contract, then prepare the next edition again.".into());
        }
        if input.parent_id.as_deref().is_none_or(|value| value.trim().is_empty()) {
            return Err("A next edition needs the contract it amends.".into());
        }
    }
    if !long_text_ok(&input.reason, 3, 4000) {
        return Err("Give agreement evidence of at least 3 characters (at most 4,000).".into());
    }
    if !matches!(input.cycle.as_str(), "monthly" | "once" | "usage") {
        return Err("Choose a billing cycle.".into());
    }
    match input.pricing.kind.as_str() {
        "flat" => {
            let amount = input.pricing.amount.as_deref().unwrap_or("");
            if instrument_money_minor(amount.trim()).is_none() {
                return Err("Give the flat price as an amount such as 100.01.".into());
            }
        }
        "tier" => {
            if input.pricing.tiers.is_empty() || input.pricing.tiers.len() > 100 {
                return Err("Give at least one graduated tier.".into());
            }
            for tier in &input.pricing.tiers {
                if instrument_money_minor(tier.unit_price.trim()).is_none() {
                    return Err("Each tier unit price must be an amount such as 2.00.".into());
                }
                if let Some(up_to) = tier.up_to {
                    if up_to < 1 {
                        return Err("Each tier upTo must be a positive unit count or unlimited.".into());
                    }
                }
            }
        }
        _ => return Err("Choose flat or graduated pricing.".into()),
    }
    if input.receivable_account_id.trim().is_empty() || input.deferred_account_id.trim().is_empty() {
        return Err("Choose receivable and deferred revenue accounts.".into());
    }
    if !(0..=10_000).contains(&input.tax_bps) {
        return Err("VAT rate must be between 0 and 10,000 basis points.".into());
    }
    if input.obligations.is_empty() || input.obligations.len() > 100 {
        return Err("Give at least one obligation.".into());
    }
    let mut keys: Vec<&str> = Vec::new();
    for obligation in &input.obligations {
        if obligation.key.trim().is_empty() || obligation.name.trim().is_empty() {
            return Err("Each obligation needs a key and name.".into());
        }
        if keys.contains(&obligation.key.trim()) {
            return Err("Obligation keys must be unique.".into());
        }
        keys.push(obligation.key.trim());
        if instrument_money_minor(obligation.standalone_price.trim()).is_none() {
            return Err("Each standalone price must be an amount such as 100.00.".into());
        }
        if obligation.revenue_account_id.trim().is_empty() {
            return Err("Each obligation needs a revenue account.".into());
        }
        match obligation.mode.as_str() {
            "point" | "monthly" => {
                if !obligation.milestones.is_empty() {
                    return Err("Only milestone obligations carry milestones.".into());
                }
            }
            "milestone" => {
                if obligation.milestones.is_empty() {
                    return Err("A milestone obligation needs at least one milestone.".into());
                }
                for milestone in &obligation.milestones {
                    if !valid_date(milestone.date.trim()) || milestone.weight < 1 {
                        return Err("Each milestone needs a valid date and a positive weight.".into());
                    }
                }
            }
            _ => return Err("Obligation mode must be point, monthly or milestone.".into()),
        }
    }
    Ok(())
}

pub fn business_contract_prepare_body(input: &BusinessContractPrepareInput) -> Result<String, String> {
    validate_business_contract_prepare(input)?;
    let mut dimensions = serde_json::Map::new();
    for (key, value) in &input.dimensions {
        dimensions.insert(key.trim().to_owned(), Value::String(value.trim().to_owned()));
    }
    let pricing = match input.pricing.kind.as_str() {
        "tier" => serde_json::json!({
            "kind": "tier",
            "tiers": input.pricing.tiers.iter().map(|tier| serde_json::json!({
                "upTo": tier.up_to,
                "unitPrice": tier.unit_price.trim(),
            })).collect::<Vec<_>>(),
        }),
        _ => serde_json::json!({
            "kind": "flat",
            "amount": input.pricing.amount.as_deref().unwrap_or("").trim(),
        }),
    };
    let mut body = serde_json::json!({
        "chartId": input.chart_id.trim(),
        "partyId": input.party_id.trim(),
        "number": input.number.trim(),
        "name": input.name.trim(),
        "currency": input.currency.trim(),
        "startDate": input.start_date.trim(),
        "endDate": input.end_date.trim(),
        "reason": input.reason.trim(),
        "cycle": input.cycle.trim(),
        "pricing": pricing,
        "receivableAccountId": input.receivable_account_id.trim(),
        "deferredAccountId": input.deferred_account_id.trim(),
        "taxBps": input.tax_bps,
        "dimensions": Value::Object(dimensions),
        "obligations": input.obligations.iter().map(|obligation| serde_json::json!({
            "key": obligation.key.trim(),
            "name": obligation.name.trim(),
            "standalonePrice": obligation.standalone_price.trim(),
            "revenueAccountId": obligation.revenue_account_id.trim(),
            "mode": obligation.mode.trim(),
            "milestones": obligation.milestones.iter().map(|milestone| serde_json::json!({
                "date": milestone.date.trim(),
                "weight": milestone.weight,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    if let Some(parent_id) = &input.parent_id {
        body["parentId"] = Value::String(parent_id.trim().to_owned());
    }
    if let Some(expected) = input.expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    if let Some(tax_code) = &input.tax_code {
        if !tax_code.trim().is_empty() {
            body["taxCode"] = Value::String(tax_code.trim().to_owned());
        }
    }
    if let Some(tax_account) = &input.tax_account_id {
        if !tax_account.trim().is_empty() {
            body["taxAccountId"] = Value::String(tax_account.trim().to_owned());
        }
    }
    Ok(body.to_string())
}

pub fn validate_business_bill(input: &BusinessBillInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the contract, then prepare the invoice again.".into());
    }
    if let Some(month) = &input.month {
        if !month.trim().is_empty() && !tax_month_ok(month.trim()) {
            return Err("Billing month must be YYYY-MM.".into());
        }
    }
    if !valid_date(input.invoice_date.trim()) || !valid_date(input.due_date.trim()) {
        return Err("Choose valid invoice and due dates.".into());
    }
    if input.usage_units < 0 {
        return Err("Usage units cannot be negative.".into());
    }
    if input.usage_units > 0 && input.usage_evidence.trim().is_empty() {
        return Err("Usage billing needs usage evidence.".into());
    }
    Ok(())
}

pub fn business_bill_body(input: &BusinessBillInput) -> Result<String, String> {
    validate_business_bill(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "invoiceDate": input.invoice_date.trim(),
        "dueDate": input.due_date.trim(),
        "usageUnits": input.usage_units,
        "usageEvidence": input.usage_evidence.trim(),
    });
    if let Some(month) = &input.month {
        if !month.trim().is_empty() {
            body["month"] = Value::String(month.trim().to_owned());
        }
    }
    Ok(body.to_string())
}

pub fn business_contract_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-business-contract-prepare", nonce)
}

pub fn business_contract_decision_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "approve" => fixed_nonce_key("finance-business-contract-approve", nonce),
        "reject" => fixed_nonce_key("finance-business-contract-reject", nonce),
        "cancel" => fixed_nonce_key("finance-business-contract-cancel", nonce),
        _ => None,
    }
}

pub fn business_contract_bill_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-business-contract-bill", nonce)
}

pub fn contract_csv_rows(text: &str) -> Result<Vec<std::collections::BTreeMap<String, String>>, String> {
    if text.chars().count() > 5_000_000 {
        return Err("CSV is too large.".into());
    }
    let chars: Vec<char> = text.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut ended_quote = false;
    let mut index = 0;
    while index < chars.len() {
        let current = chars[index];
        if quoted {
            if current == '"' {
                if chars.get(index + 1) == Some(&'"') {
                    cell.push('"');
                    index += 1;
                } else {
                    quoted = false;
                    ended_quote = true;
                }
            } else {
                cell.push(current);
            }
            index += 1;
            continue;
        }
        if current == '"' {
            if !cell.is_empty() || ended_quote {
                return Err("Invalid CSV quote.".into());
            }
            quoted = true;
        } else if current == ',' {
            row.push(std::mem::take(&mut cell));
            ended_quote = false;
        } else if current == '\n' || current == '\r' {
            if current == '\r' && chars.get(index + 1) == Some(&'\n') {
                index += 1;
            }
            row.push(std::mem::take(&mut cell));
            ended_quote = false;
            if row.iter().any(|value| !value.is_empty()) {
                rows.push(row.clone());
            }
            row.clear();
        } else {
            if ended_quote {
                return Err("Unexpected text after a quoted field.".into());
            }
            cell.push(current);
        }
        index += 1;
    }
    if quoted {
        return Err("Unclosed CSV quote.".into());
    }
    if !cell.is_empty() || !row.is_empty() || ended_quote {
        row.push(cell);
        if row.iter().any(|value| !value.is_empty()) {
            rows.push(row);
        }
    }
    if rows.len() < 2 || rows.len() > 10_001 {
        return Err("CSV needs a header and 1-10,000 data rows.".into());
    }
    let header: Vec<String> = rows[0]
        .iter()
        .map(|value| value.trim_start_matches('\u{feff}').trim().to_owned())
        .collect();
    if header.iter().any(|value| value.is_empty()) {
        return Err("CSV headers must be nonempty and unique.".into());
    }
    let mut seen: Vec<&String> = Vec::new();
    for name in &header {
        if seen.contains(&name) {
            return Err("CSV headers must be nonempty and unique.".into());
        }
        seen.push(name);
    }
    let mut out = Vec::new();
    for (position, raw) in rows.iter().skip(1).enumerate() {
        if raw.len() != header.len() {
            return Err(format!("CSV row {} has the wrong number of columns.", position + 2));
        }
        let mut record = std::collections::BTreeMap::new();
        for (name, value) in header.iter().zip(raw.iter()) {
            record.insert(name.clone(), value.trim().to_owned());
        }
        out.push(record);
    }
    Ok(out)
}

pub fn parse_contract_obligations(
    text: &str,
    accounts: &[ContractAccount],
) -> Result<Vec<ContractObligationInput>, String> {
    let rows = contract_csv_rows(text)?;
    let mut out = Vec::new();
    for row in &rows {
        let code = row.get("revenueAccountCode").map(String::as_str).unwrap_or("");
        let account = accounts
            .iter()
            .find(|account| account.code == code)
            .ok_or_else(|| format!("Unknown revenue account code {code}."))?;
        let milestones_raw = row.get("milestones").map(String::as_str).unwrap_or("");
        let mut milestones = Vec::new();
        if !milestones_raw.trim().is_empty() {
            for part in milestones_raw.split('|') {
                let (date, weight) = part.split_once(':').ok_or("Milestones use date:weight separated by |.")?;
                let weight: i64 = weight.trim().parse().map_err(|_| "Milestone weight must be a whole number.".to_string())?;
                milestones.push(ContractMilestoneInput {
                    date: date.trim().to_owned(),
                    weight,
                });
            }
        }
        out.push(ContractObligationInput {
            key: row.get("key").cloned().unwrap_or_default(),
            name: row.get("name").cloned().unwrap_or_default(),
            standalone_price: row.get("standalonePrice").cloned().unwrap_or_default(),
            revenue_account_id: account.id.clone(),
            mode: row.get("mode").cloned().unwrap_or_default(),
            milestones,
        });
    }
    Ok(out)
}

pub fn parse_contract_tiers(text: &str) -> Result<Vec<ContractTierInput>, String> {
    let rows = contract_csv_rows(text)?;
    let mut out = Vec::new();
    for row in &rows {
        let up_to_raw = row.get("upTo").map(String::as_str).unwrap_or("").trim();
        let up_to = if up_to_raw == "unlimited" {
            None
        } else {
            Some(up_to_raw.parse::<i64>().map_err(|_| "Tier upTo must be a whole number or unlimited.".to_string())?)
        };
        out.push(ContractTierInput {
            up_to,
            unit_price: row.get("unitPrice").cloned().unwrap_or_default(),
        });
    }
    Ok(out)
}

pub fn parse_contract_dimensions(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or("Dimensions use one code=value per line.")?;
        let key = key.trim();
        if key.is_empty() {
            return Err("Dimension code cannot be empty.".into());
        }
        if out.iter().any(|(existing, _)| existing == key) {
            return Err("Dimension codes must be unique.".into());
        }
        out.push((key.to_owned(), value.trim().to_owned()));
    }
    out.sort();
    Ok(out)
}

fn sales_invoice_row_of(row: &Value) -> Option<SalesInvoiceRow> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "in_review" | "posted" | "partially_paid" | "paid" | "voided" | "no_charge_confirmed"
    ) {
        return None;
    }
    Some(SalesInvoiceRow {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        number: opt_str(row, "number")
            .filter(|value| !value.is_empty())
            .or_else(|| req_text(row, "invoice_number"))?,
        party_id: req_text(row, "party_id")?,
        party_name: req_text(row, "party_name")?,
        invoice_date: opt_str(row, "date")
            .filter(|value| valid_date(value))
            .or_else(|| req_text(row, "invoice_date").filter(|value| valid_date(value)))?,
        due_date: req_text(row, "due_date").filter(|value| valid_date(value))?,
        currency: req_text(row, "currency").filter(|value| value.chars().count() == 3)?,
        subtotal_minor: req_minor(row, "subtotal_minor").filter(|value| *value >= 0)?,
        tax_minor: req_minor(row, "tax_minor").filter(|value| *value >= 0)?,
        total_minor: req_minor(row, "total_minor").filter(|value| *value >= 0)?,
        outstanding_minor: req_minor(row, "outstanding_minor").filter(|value| *value >= 0)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
    })
}

fn sales_money_row_of(row: &Value) -> Option<SalesMoneyRow> {
    Some(SalesMoneyRow {
        currency: req_text(row, "currency").filter(|value| value.chars().count() == 3)?,
        awaiting_minor: match row.get("awaiting_minor") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 0)?),
        },
        overdue_minor: match row.get("overdue_minor") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 0)?),
        },
        received_minor: match row.get("received_minor") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().filter(|number| *number >= 0)?),
        },
    })
}

fn sales_invoice_list_of(
    data: &Value,
    access: Access,
) -> Result<SalesInvoiceListData, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed sales invoice list".into());
    let page = data.get("page").ok_or_else(malformed)?;
    Ok(SalesInvoiceListData {
        items: tax_rows(page, "items", sales_invoice_row_of).ok_or_else(malformed)?,
        summary: tax_rows(data, "summary", sales_money_row_of).ok_or_else(malformed)?,
        received: tax_rows(data, "received", sales_money_row_of).ok_or_else(malformed)?,
        next_cursor: opt_str(page, "nextCursor").filter(|value| !value.is_empty()),
        previous_cursor: opt_str(page, "previousCursor").filter(|value| !value.is_empty()),
        has_more: page
            .get("hasMore")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
        permission_required: opt_str(data, "permissionRequired").filter(|value| !value.is_empty()),
        access,
    })
}

fn created_sales_invoice_of(data: &Value) -> Result<CreatedSalesInvoice, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed created sales invoice".into());
    let created = CreatedSalesInvoice {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        number: req_text(data, "number").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        total: req_text(data, "total")
            .filter(|value| instrument_money_minor(value).is_some())
            .ok_or_else(malformed)?,
        outstanding: req_text(data, "outstanding")
            .filter(|value| instrument_money_minor(value).is_some())
            .ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    if !matches!(created.status.as_str(), "draft" | "posted") {
        return Err(malformed());
    }
    Ok(created)
}

fn sales_chart_of(row: &Value) -> Option<SalesChartRef> {
    Some(SalesChartRef {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        base_currency: req_text(row, "base_currency").filter(|value| value.chars().count() == 3)?,
        status: req_text(row, "status")?,
    })
}

fn sales_account_of(row: &Value) -> Option<SalesAccountRef> {
    Some(SalesAccountRef {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id")?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        category: req_text(row, "category")?,
        currency: req_text(row, "currency")?,
        status: req_text(row, "status")?,
        control_kind: opt_str(row, "control_kind").filter(|value| !value.is_empty()),
    })
}

fn sales_party_of(row: &Value) -> Option<SalesPartyRef> {
    Some(SalesPartyRef {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        kind: req_text(row, "kind")?,
        status: req_text(row, "status")?,
    })
}

fn sales_defaults_edition_of(row: &Value) -> Option<SalesDefaultsEdition> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "approved" | "rejected") {
        return None;
    }
    Some(SalesDefaultsEdition {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id")?,
        currency: req_text(row, "currency").filter(|value| value.chars().count() == 3)?,
        receivable_account_id: req_text(row, "receivable_account_id")?,
        revenue_account_id: req_text(row, "revenue_account_id")?,
        tax_account_id: opt_str(row, "tax_account_id").filter(|value| !value.is_empty()),
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        reason: req_text(row, "reason")?,
        created_by: req_text(row, "created_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        review_reason: opt_str(row, "review_reason").filter(|value| !value.is_empty()),
    })
}

fn sales_defaults_issue_of(row: &Value) -> Option<SalesDefaultsIssue> {
    Some(SalesDefaultsIssue {
        currency: req_text(row, "currency").filter(|value| value.chars().count() == 3)?,
        message: req_text(row, "message")?,
    })
}

fn sales_defaults_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<SalesDefaultsWorkspaceData, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed sales defaults workspace".into());
    let options = data.get("options").ok_or_else(malformed)?;
    let usable_raw = data
        .get("usableDefaults")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut usable_defaults = Vec::new();
    for value in usable_raw {
        usable_defaults.push(
            value
                .as_str()
                .filter(|text| !text.is_empty())
                .ok_or_else(malformed)?
                .to_owned(),
        );
    }
    Ok(SalesDefaultsWorkspaceData {
        editions: tax_rows(data, "editions", sales_defaults_edition_of).ok_or_else(malformed)?,
        charts: tax_rows(options, "charts", sales_chart_of).ok_or_else(malformed)?,
        accounts: tax_rows(options, "accounts", sales_account_of).ok_or_else(malformed)?,
        parties: tax_rows(options, "parties", sales_party_of).ok_or_else(malformed)?,
        usable_defaults,
        issues: tax_rows(data, "issues", sales_defaults_issue_of).ok_or_else(malformed)?,
        access,
        viewer_id,
    })
}

fn sales_defaults_outcome_of(data: &Value) -> Result<SalesDefaultsOutcome, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed sales defaults outcome".into());
    Ok(SalesDefaultsOutcome {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    })
}

fn sales_receipt_detail_of(data: &Value, id: &str) -> Option<SalesReceiptDetail> {
    let status = req_text(data, "status")?;
    if !matches!(status.as_str(), "issued" | "cancelled") {
        return None;
    }
    let receipt = data.get("receipt")?;
    let snapshot = data.get("snapshot")?;
    let allocations_raw = snapshot.get("allocations")?.as_array()?;
    let mut allocations = Vec::new();
    for row in allocations_raw {
        allocations.push(SalesReceiptAllocation {
            invoice_id: req_text(row, "invoiceId").filter(|value| !value.is_empty())?,
            invoice_number: req_text(row, "invoiceNumber")?,
            amount_minor: req_minor(row, "amountMinor").filter(|value| *value >= 0)?,
        });
    }
    Some(SalesReceiptDetail {
        id: req_text(receipt, "id").filter(|value| !value.is_empty())?,
        payment_id: req_text(receipt, "payment_id")?,
        document_number: req_text(receipt, "document_number")?,
        receipt_date: req_text(receipt, "receipt_date").filter(|value| valid_date(value))?,
        currency: req_text(receipt, "currency").filter(|value| value.chars().count() == 3)?,
        amount_minor: req_minor(receipt, "amount_minor").filter(|value| *value >= 0)?,
        issued_by: req_text(receipt, "issued_by")?,
        payment_version: req_minor(receipt, "payment_version").filter(|value| *value >= 1)?,
        sha256: req_text(data, "sha256")?,
        status,
        company_name: req_text(snapshot, "companyName")?,
        customer_name: req_text(snapshot, "customerName")?,
        customer_code: req_text(snapshot, "customerCode").unwrap_or_default(),
        snapshot_date: req_text(snapshot, "date").unwrap_or_default(),
        bank_reference: req_text(snapshot, "bankReference").unwrap_or_default(),
        journal_id: req_text(snapshot, "journalId").unwrap_or_default(),
        allocations,
    })
    .filter(|detail| detail.id == id)
}

fn sales_receipt_export_of(data: &Value) -> Option<SalesReceiptExportData> {
    Some(SalesReceiptExportData {
        content: req_text(data, "content")?,
        sha256: req_text(data, "sha256")?,
        document_number: req_text(data, "documentNumber")?,
    })
}

fn issued_sales_receipt_of(
    data: &Value,
    payment_id: &str,
) -> Result<IssuedSalesReceipt, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed issued sales receipt".into());
    let issued = IssuedSalesReceipt {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
    };
    let _ = payment_id;
    Ok(issued)
}

fn currency_upper_ok(text: &str) -> bool {
    text.chars().count() == 3 && text.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn quantity_ok(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.len() > 32 {
        return false;
    }
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => {
            if fraction.is_empty()
                || fraction.len() > 6
                || !fraction.bytes().all(|byte| byte.is_ascii_digit())
            {
                return false;
            }
            (whole, fraction)
        }
        None => (text, ""),
    };
    if whole.is_empty() || !whole.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    whole.bytes().any(|byte| byte != b'0') || fraction.bytes().any(|byte| byte != b'0')
}

pub fn validate_sales_invoice_create(input: &SalesInvoiceCreateInput) -> Result<(), String> {
    if input.party_id.trim().is_empty() || input.party_id.trim().chars().count() > 200 {
        return Err("Choose the customer.".into());
    }
    if !valid_date(input.invoice_date.trim()) || !valid_date(input.due_date.trim()) {
        return Err("Choose valid invoice and due dates.".into());
    }
    if input.due_date.trim() < input.invoice_date.trim() {
        return Err("Due date must not be before invoice date.".into());
    }
    if !currency_upper_ok(input.currency.trim()) {
        return Err("Currency must be a three-letter code.".into());
    }
    if !input.completion_confirmed {
        return Err("Confirm the services are completed before invoicing.".into());
    }
    let note_len = input.completion_note.trim().chars().count();
    if !(3..=2000).contains(&note_len) {
        return Err("Give completion evidence of at least 3 characters (at most 2,000).".into());
    }
    if input.lines.is_empty() || input.lines.len() > 100 {
        return Err("Give at least one service line.".into());
    }
    for line in &input.lines {
        let description = line.description.trim().chars().count();
        if description == 0 || description > 1000 {
            return Err("Each service line needs a description of at most 1,000 characters.".into());
        }
        if !quantity_ok(&line.quantity) {
            return Err("Each quantity must be a positive amount such as 1.5.".into());
        }
        if instrument_money_minor(line.unit_price.trim()).filter(|value| *value > 0).is_none() {
            return Err("Each unit price must be an amount such as 100.01.".into());
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            return Err("VAT rate must be between 0 and 10,000 basis points.".into());
        }
    }
    Ok(())
}

pub fn sales_invoice_create_body(input: &SalesInvoiceCreateInput) -> Result<String, String> {
    validate_sales_invoice_create(input)?;
    Ok(serde_json::json!({
        "partyId": input.party_id.trim(),
        "invoiceDate": input.invoice_date.trim(),
        "dueDate": input.due_date.trim(),
        "currency": input.currency.trim(),
        "completionConfirmed": input.completion_confirmed,
        "completionNote": input.completion_note.trim(),
        "lines": input.lines.iter().map(|line| serde_json::json!({
            "description": line.description.trim(),
            "quantity": line.quantity.trim(),
            "unitPrice": line.unit_price.trim(),
            "taxBps": line.tax_bps,
        })).collect::<Vec<_>>(),
    })
    .to_string())
}

pub fn validate_sales_defaults_prepare(input: &SalesDefaultsPrepareInput) -> Result<(), String> {
    if input.chart_id.trim().is_empty() {
        return Err("Choose a ledger.".into());
    }
    if !currency_upper_ok(input.currency.trim()) {
        return Err("Currency must be a three-letter code.".into());
    }
    if input.receivable_account_id.trim().is_empty() || input.revenue_account_id.trim().is_empty() {
        return Err("Choose trade receivables and sales revenue accounts.".into());
    }
    if input.receivable_account_id.trim() == input.revenue_account_id.trim() {
        return Err("Receivables and revenue must be different accounts.".into());
    }
    if let Some(tax) = &input.tax_account_id {
        let tax = tax.trim();
        if !tax.is_empty() && (tax == input.receivable_account_id.trim() || tax == input.revenue_account_id.trim()) {
            return Err("The VAT account must differ from receivables and revenue.".into());
        }
    }
    let reason_len = input.reason.trim().chars().count();
    if !(10..=2000).contains(&reason_len) {
        return Err("Give a reason of at least 10 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn sales_defaults_prepare_body(input: &SalesDefaultsPrepareInput) -> Result<String, String> {
    validate_sales_defaults_prepare(input)?;
    let mut body = serde_json::json!({
        "chartId": input.chart_id.trim(),
        "currency": input.currency.trim(),
        "receivableAccountId": input.receivable_account_id.trim(),
        "revenueAccountId": input.revenue_account_id.trim(),
        "reason": input.reason.trim(),
    });
    if let Some(tax) = &input.tax_account_id {
        if !tax.trim().is_empty() {
            body["taxAccountId"] = Value::String(tax.trim().to_owned());
        }
    }
    Ok(body.to_string())
}

pub fn validate_sales_defaults_decide(input: &SalesDefaultsDecideInput) -> Result<(), String> {
    if !matches!(input.action.as_str(), "approve" | "reject") {
        return Err("Choose approve or reject.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the sales defaults, then review them again.".into());
    }
    let reason_len = input.reason.trim().chars().count();
    if !(10..=2000).contains(&reason_len) {
        return Err("Give a review reason of at least 10 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn sales_defaults_decide_body(input: &SalesDefaultsDecideInput) -> Result<String, String> {
    validate_sales_defaults_decide(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "action": input.action.trim(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn sales_invoice_create_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-sales-invoice-create", nonce)
}

pub fn sales_defaults_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-sales-defaults-prepare", nonce)
}

pub fn sales_defaults_decision_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "approve" => fixed_nonce_key("finance-sales-defaults-approve", nonce),
        "reject" => fixed_nonce_key("finance-sales-defaults-reject", nonce),
        _ => None,
    }
}

pub fn sales_receipt_issue_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-sales-receipt-issue", nonce)
}

fn billing_result_totals(data: &Value) -> Option<(String, String, String, String, String)> {
    let result = data.get("result")?;
    Some((
        req_text(result, "serviceFrom").filter(|value| valid_date(value))?,
        req_text(result, "serviceTo").filter(|value| valid_date(value))?,
        req_text(result, "subtotal").filter(|value| instrument_money_minor(value).is_some())?,
        req_text(result, "tax").filter(|value| instrument_money_minor(value).is_some())?,
        req_text(result, "total").filter(|value| instrument_money_minor(value).is_some())?,
    ))
}

fn prepared_billing_correction_of(
    data: &Value,
    bill_id: &str,
) -> Result<PreparedBillingCorrection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared billing correction".into());
    let (_from, _to, subtotal, tax, total) =
        billing_result_totals(data).ok_or_else(malformed)?;
    let prepared = PreparedBillingCorrection {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
        credit_total: req_text(data, "creditTotal")
            .filter(|value| instrument_money_minor(value).is_some())
            .ok_or_else(malformed)?,
        source_hash: req_text(data, "sourceHash").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        subtotal,
        tax,
        total,
    };
    let _ = bill_id;
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_billing_correction_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    action: &str,
) -> Result<DecidedBillingCorrection, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed billing correction decision".into());
    let minor_opt = |key: &str| -> Option<Option<i64>> {
        match data.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(value) => value.as_i64().filter(|number| *number >= 0).map(Some),
        }
    };
    let decided = DecidedBillingCorrection {
        id: req_text(data, "id").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        status: req_text(data, "status").filter(|value| !value.is_empty()).ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
        credit_journal_id: opt_str(data, "creditJournalId").filter(|value| !value.is_empty()),
        replacement_bill_id: opt_str(data, "replacementBillId").filter(|value| !value.is_empty()),
        credited_minor: minor_opt("creditedMinor").ok_or_else(malformed)?,
        refund_minor: minor_opt("refundMinor").ok_or_else(malformed)?,
        refund_id: opt_str(data, "refundId").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if action == "post" { "posted" } else { "rejected" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    Ok(decided)
}

fn validate_billing_fields(billing: &BusinessBillingFields) -> Result<(), String> {
    if let Some(month) = &billing.month {
        if !month.trim().is_empty() && !tax_month_ok(month.trim()) {
            return Err("Billing month must be YYYY-MM.".into());
        }
    }
    if !valid_date(billing.invoice_date.trim()) || !valid_date(billing.due_date.trim()) {
        return Err("Choose valid invoice and due dates.".into());
    }
    if !(0..=1_000_000_000).contains(&billing.usage_units) {
        return Err("Usage units are out of range.".into());
    }
    if billing.usage_evidence.trim().encode_utf16().count() > 2000 {
        return Err("Usage evidence is too long.".into());
    }
    Ok(())
}

fn validate_optional_pricing(pricing: &Option<ContractPricing>) -> Result<(), String> {
    let Some(pricing) = pricing else {
        return Ok(());
    };
    match pricing.kind.as_str() {
        "flat" => {
            let amount = pricing.amount.as_deref().unwrap_or("");
            if instrument_money_minor(amount.trim()).is_none() {
                return Err("Give the replacement flat price as an amount such as 100.01.".into());
            }
        }
        "tier" => {
            if pricing.tiers.is_empty() || pricing.tiers.len() > 100 {
                return Err("Give at least one graduated tier.".into());
            }
            for tier in &pricing.tiers {
                if instrument_money_minor(tier.unit_price.trim()).is_none() {
                    return Err("Each tier unit price must be an amount such as 2.00.".into());
                }
                if let Some(up_to) = tier.up_to {
                    if up_to < 1 {
                        return Err("Each tier upTo must be a positive unit count or unlimited.".into());
                    }
                }
            }
        }
        _ => return Err("Choose flat or graduated pricing.".into()),
    }
    Ok(())
}

fn validate_optional_obligations(
    obligations: &Option<Vec<ContractObligationInput>>,
) -> Result<(), String> {
    let Some(obligations) = obligations else {
        return Ok(());
    };
    if obligations.is_empty() || obligations.len() > 100 {
        return Err("Give at least one obligation, or leave the allocation unchanged.".into());
    }
    let mut keys: Vec<&str> = Vec::new();
    for obligation in obligations {
        if obligation.key.trim().is_empty() || obligation.name.trim().is_empty() {
            return Err("Each obligation needs a key and name.".into());
        }
        if keys.contains(&obligation.key.trim()) {
            return Err("Obligation keys must be unique.".into());
        }
        keys.push(obligation.key.trim());
        if instrument_money_minor(obligation.standalone_price.trim()).is_none() {
            return Err("Each standalone price must be an amount such as 100.00.".into());
        }
        if obligation.revenue_account_id.trim().is_empty() {
            return Err("Each obligation needs a revenue account.".into());
        }
        match obligation.mode.as_str() {
            "point" | "monthly" => {
                if !obligation.milestones.is_empty() {
                    return Err("Only milestone obligations carry milestones.".into());
                }
            }
            "milestone" => {
                if obligation.milestones.is_empty() {
                    return Err("A milestone obligation needs at least one milestone.".into());
                }
                for milestone in &obligation.milestones {
                    if !valid_date(milestone.date.trim()) || milestone.weight < 1 {
                        return Err("Each milestone needs a valid date and a positive weight.".into());
                    }
                }
            }
            _ => return Err("Obligation mode must be point, monthly or milestone.".into()),
        }
    }
    Ok(())
}

fn billing_fields_json(billing: &BusinessBillingFields) -> Value {
    let mut body = serde_json::json!({
        "invoiceDate": billing.invoice_date.trim(),
        "dueDate": billing.due_date.trim(),
        "usageUnits": billing.usage_units,
        "usageEvidence": billing.usage_evidence.trim(),
    });
    if let Some(month) = &billing.month {
        if !month.trim().is_empty() {
            body["month"] = Value::String(month.trim().to_owned());
        }
    }
    body
}

fn pricing_json(pricing: &ContractPricing) -> Value {
    match pricing.kind.as_str() {
        "tier" => serde_json::json!({
            "kind": "tier",
            "tiers": pricing.tiers.iter().map(|tier| serde_json::json!({
                "upTo": tier.up_to,
                "unitPrice": tier.unit_price.trim(),
            })).collect::<Vec<_>>(),
        }),
        _ => serde_json::json!({
            "kind": "flat",
            "amount": pricing.amount.as_deref().unwrap_or("").trim(),
        }),
    }
}

fn obligations_json(obligations: &[ContractObligationInput]) -> Value {
    Value::Array(
        obligations
            .iter()
            .map(|obligation| {
                serde_json::json!({
                    "key": obligation.key.trim(),
                    "name": obligation.name.trim(),
                    "standalonePrice": obligation.standalone_price.trim(),
                    "revenueAccountId": obligation.revenue_account_id.trim(),
                    "mode": obligation.mode.trim(),
                    "milestones": obligation.milestones.iter().map(|milestone| serde_json::json!({
                        "date": milestone.date.trim(),
                        "weight": milestone.weight,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

pub fn validate_business_bill_revision(input: &BusinessBillRevisionInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the bill, then prepare the corrected edition again.".into());
    }
    if let Some(version) = input.invoice_expected_version {
        if !(1..=9_007_199_254_740_990).contains(&version) {
            return Err("Refresh the bill, then prepare the corrected edition again.".into());
        }
    }
    validate_billing_fields(&input.billing)?;
    validate_optional_pricing(&input.pricing)?;
    validate_optional_obligations(&input.obligations)?;
    if !long_text_ok(&input.reason, 3, 2000) {
        return Err("Give a correction reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn business_bill_revision_body(input: &BusinessBillRevisionInput) -> Result<String, String> {
    validate_business_bill_revision(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "billing": billing_fields_json(&input.billing),
        "reason": input.reason.trim(),
    });
    if let Some(version) = input.invoice_expected_version {
        body["invoiceExpectedVersion"] = serde_json::json!(version);
    }
    if let Some(pricing) = &input.pricing {
        body["pricing"] = pricing_json(pricing);
    }
    if let Some(obligations) = &input.obligations {
        body["obligations"] = obligations_json(obligations);
    }
    Ok(body.to_string())
}

pub fn validate_business_bill_correction(input: &BusinessBillCorrectionInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version)
        || !(1..=9_007_199_254_740_990).contains(&input.invoice_expected_version)
    {
        return Err("Refresh the bill, then prepare the credit and replacement again.".into());
    }
    validate_billing_fields(&input.billing)?;
    validate_optional_pricing(&input.pricing)?;
    validate_optional_obligations(&input.obligations)?;
    if !long_text_ok(&input.reason, 3, 2000) {
        return Err("Give a correction reason of at least 3 characters (at most 2,000).".into());
    }
    let number_len = input.number.trim().encode_utf16().count();
    if !(1..=100).contains(&number_len) {
        return Err("Give a credit note number of at most 100 characters.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open correction period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    Ok(())
}

pub fn business_bill_correction_body(input: &BusinessBillCorrectionInput) -> Result<String, String> {
    validate_business_bill_correction(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "invoiceExpectedVersion": input.invoice_expected_version,
        "billing": billing_fields_json(&input.billing),
        "reason": input.reason.trim(),
        "number": input.number.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
    });
    if let Some(pricing) = &input.pricing {
        body["pricing"] = pricing_json(pricing);
    }
    if let Some(obligations) = &input.obligations {
        body["obligations"] = obligations_json(obligations);
    }
    Ok(body.to_string())
}

pub fn billing_correction_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the correction, then decide it again.".into());
    }
    if !long_text_ok(reason, 10, 2000) {
        return Err("Give a decision reason of at least 10 characters (at most 2,000).".into());
    }
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn business_bill_revision_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-business-bill-revision", nonce)
}

pub fn business_bill_correction_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-business-bill-correction", nonce)
}

pub fn billing_correction_decision_key(action: &str, nonce: &str) -> Option<String> {
    match action {
        "post" => fixed_nonce_key("finance-billing-correction-post", nonce),
        "reject" => fixed_nonce_key("finance-billing-correction-reject", nonce),
        _ => None,
    }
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

fn accrual_schedule_detail_of(
    workspace: &AccrualWorkspace,
    id: &str,
) -> AccrualScheduleDetailOutcome {
    let mut found = workspace
        .schedules
        .iter()
        .filter(|schedule| schedule.id == id);
    let schedule = match (found.next(), found.next()) {
        (None, _) => return AccrualScheduleDetailOutcome::Missing,
        (Some(_), Some(_)) => return AccrualScheduleDetailOutcome::Duplicate,
        (Some(schedule), None) => schedule,
    };
    AccrualScheduleDetailOutcome::Found(AccrualScheduleDetail {
        schedule: schedule.clone(),
        runs: workspace
            .runs
            .iter()
            .filter(|run| run.schedule_id == id)
            .cloned()
            .collect(),
        access: workspace.access.clone(),
        current_user_id: workspace.current_user_id.clone(),
    })
}

fn accrual_run_detail_of(workspace: &AccrualWorkspace, id: &str) -> AccrualRunDetailOutcome {
    let mut found = workspace.runs.iter().filter(|run| run.id == id);
    let run = match (found.next(), found.next()) {
        (None, _) => return AccrualRunDetailOutcome::Missing,
        (Some(_), Some(_)) => return AccrualRunDetailOutcome::Duplicate,
        (Some(run), None) => run,
    };
    let mut schedules = workspace
        .schedules
        .iter()
        .filter(|schedule| schedule.id == run.schedule_id);
    let schedule = match (schedules.next(), schedules.next()) {
        (None, _) => None,
        (Some(schedule), None) => Some(schedule.clone()),
        (Some(_), Some(_)) => return AccrualRunDetailOutcome::Duplicate,
    };
    AccrualRunDetailOutcome::Found(AccrualRunDetail {
        run: run.clone(),
        schedule,
        access: workspace.access.clone(),
        current_user_id: workspace.current_user_id.clone(),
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

fn statement_package_of(row: &Value) -> Option<StatementPackage> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "issued" | "rejected" | "cancelled"
    ) {
        return None;
    }
    Some(StatementPackage {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
        comparative_start_date: req_text(row, "comparative_start_date")
            .filter(|value| valid_date(value))?,
        comparative_end_date: req_text(row, "comparative_end_date")
            .filter(|value| valid_date(value))?,
        edition: req_minor(row, "edition")?,
        previous_package_id: opt_text(row, "previous_package_id")?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        prepared_by: req_text(row, "prepared_by").filter(|value| !value.is_empty())?,
    })
}

fn statement_packages_of(data: &Value) -> Result<Vec<StatementPackage>, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed statement packages".into());
    let rows = data
        .get("packages")
        .and_then(Value::as_array)
        .ok_or_else(|| FinanceError::Unavailable("missing statement packages list".into()))?;
    rows.iter()
        .map(|row| statement_package_of(row).ok_or_else(malformed))
        .collect()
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
    company: Option<&str>,
    access: Access,
    current_user_id: Option<String>,
) -> Result<PeriodCloseWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed period close workspace".into());
    let period_row = data.get("period").ok_or_else(malformed)?;
    let period_company = req_text(period_row, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company.is_some_and(|wanted| wanted != period_company) {
        return Err(malformed());
    }
    let period = period_close_period_of(period_row).ok_or_else(malformed)?;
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

fn supplier_batch_access_of_body(body: &str) -> Access {
    if let Some(access) = access_of_body(body) {
        return access;
    }
    let root: Value = match serde_json::from_str(body) {
        Ok(root) => root,
        Err(_) => return Access::none(),
    };
    let Some(context) = root.get("context") else {
        return Access::none();
    };
    let flag = |name: &str| context.get(name).and_then(Value::as_bool).unwrap_or(false);
    Access {
        read: flag("canRead"),
        write: flag("canCreate"),
        approve: flag("canApprove"),
        pay: flag("canPay"),
        role: None,
    }
}

fn expense_access_of_body(body: &str, company: Option<&str>) -> Result<Access, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed expense access reply".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    if root.get("data").is_none() {
        return Err(malformed());
    }
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let claimed = text_of(context, "companyId").ok_or_else(malformed)?;
    if company != Some(claimed) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    let permissions = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if permissions.iter().any(|item| item.as_str().is_none()) {
        return Err(malformed());
    }
    let has = |name: &str| permissions.iter().any(|item| item.as_str() == Some(name));
    let manage = has("people.manage");
    Ok(Access {
        read: has("expense.read") || has("expense.approve") || has("expense.pay") || manage,
        write: has("expense.prepare") || manage,
        approve: has("expense.approve"),
        pay: has("expense.pay"),
        role: Some(
            req_text(context, "role")
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?,
        ),
    })
}

fn context_user_id(body: &str) -> Option<String> {
    let root: Value = serde_json::from_str(body).ok()?;
    let context = root.get("context")?;
    req_text(context, "userId").filter(|value| !value.is_empty())
}

fn data_of(body: &str) -> Result<Value, FinanceError> {
    data_envelope(body).map_err(FinanceError::Unavailable)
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

    fn expense_access<'a>(&'a self) -> Fut<'a, Access> {
        Box::pin(async move { self.expense_access_data() })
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
            let returned_chart = data
                .get("chart")
                .and_then(|chart| req_text(chart, "id"))
                .filter(|value| !value.is_empty())
                .ok_or_else(|| FinanceError::Unavailable("missing chart".into()))?;
            if returned_chart != chart_id.trim() {
                return Err(FinanceError::Unavailable("chart id mismatch".into()));
            }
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
            created_of(&data_of(&reply.body)?, key)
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

    fn list_supplier_batches<'a>(&'a self) -> Fut<'a, SupplierBatchPage> {
        Box::pin(async move { self.supplier_batch_page() })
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

    fn create_payment<'a>(
        &'a self,
        input: &'a PaymentCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedPayment> {
        Box::pin(async move { self.create_payment_record(input, key) })
    }

    fn create_expense<'a>(
        &'a self,
        input: &'a ExpenseCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedExpense> {
        Box::pin(async move { self.create_expense_record(input, key) })
    }

    fn list_fixed_assets<'a>(&'a self) -> Fut<'a, FixedAssetPage> {
        Box::pin(async move { self.fixed_asset_page() })
    }

    fn get_fixed_asset_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<FixedAssetDetail>> {
        Box::pin(async move { self.fixed_asset_detail(id) })
    }

    fn create_fixed_asset<'a>(
        &'a self,
        input: &'a FixedAssetCreateInput,
        key: &'a str,
    ) -> Fut<'a, WrittenFixedAsset> {
        Box::pin(async move { self.create_fixed_asset_record(input, key) })
    }

    fn edit_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetEditInput,
        key: &'a str,
    ) -> Fut<'a, WrittenFixedAsset> {
        Box::pin(async move { self.edit_fixed_asset_record(id, input, key) })
    }

    fn cancel_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedAsset> {
        Box::pin(async move {
            self.cancel_fixed_asset_record(id, expected_version, reason, key)
        })
    }

    fn activate_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetActivateInput,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedAsset> {
        Box::pin(async move { self.activate_fixed_asset_record(id, input, key) })
    }

    fn depreciate_fixed_asset<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetDepreciateInput,
        key: &'a str,
    ) -> Fut<'a, DepreciatedFixedAsset> {
        Box::pin(async move { self.depreciate_fixed_asset_record(id, input, key) })
    }

    fn prepare_fixed_disposal<'a>(
        &'a self,
        id: &'a str,
        input: &'a FixedAssetDisposalInput,
        key: &'a str,
    ) -> Fut<'a, PreparedFixedDisposal> {
        Box::pin(async move { self.prepare_fixed_disposal_record(id, input, key) })
    }

    fn decide_fixed_disposal<'a>(
        &'a self,
        id: &'a str,
        post: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedFixedDisposal> {
        Box::pin(async move {
            self.decide_fixed_disposal_record(id, post, expected_version, reason, key)
        })
    }

    fn get_instrument_workspace<'a>(&'a self) -> Fut<'a, InstrumentWorkspace> {
        Box::pin(async move { self.instrument_workspace_data() })
    }

    fn prepare_instrument<'a>(
        &'a self,
        input: &'a InstrumentPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedInstrument> {
        Box::pin(async move { self.prepare_instrument_record(input, key) })
    }

    fn decide_instrument<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedInstrument> {
        Box::pin(async move {
            self.decide_instrument_record(id, approve, expected_version, reason, key)
        })
    }

    fn prepare_instrument_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a InstrumentRunPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedInstrumentRun> {
        Box::pin(async move { self.prepare_instrument_run_record(id, input, key) })
    }

    fn decide_instrument_run<'a>(
        &'a self,
        id: &'a str,
        post: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedInstrument> {
        Box::pin(async move {
            self.decide_instrument_run_record(id, post, expected_version, reason, key)
        })
    }

    fn reverse_instrument_run<'a>(
        &'a self,
        id: &'a str,
        input: &'a InstrumentReverseInput,
        key: &'a str,
    ) -> Fut<'a, ReversedInstrument> {
        Box::pin(async move { self.reverse_instrument_run_record(id, input, key) })
    }

    fn get_tax_workspace<'a>(
        &'a self,
        chart_id: Option<&'a str>,
        filing_month: Option<&'a str>,
    ) -> Fut<'a, TaxWorkspace> {
        Box::pin(async move { self.tax_workspace_data(chart_id, filing_month) })
    }

    fn get_tax_entry_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxEntryDetail>> {
        Box::pin(async move { self.tax_entry_detail(id) })
    }

    fn get_tax_correction_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxCorrectionDetail>> {
        Box::pin(async move { self.tax_correction_detail(id) })
    }

    fn get_tax_package_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxPackageDetail>> {
        Box::pin(async move { self.tax_package_detail(id) })
    }

    fn get_financial_report<'a>(
        &'a self,
        chart_id: Option<&'a str>,
        period_id: Option<&'a str>,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
    ) -> Fut<'a, FinancialReport> {
        Box::pin(
            async move { self.financial_report_data(chart_id, period_id, start_date, end_date) },
        )
    }

    fn get_today<'a>(&'a self) -> Fut<'a, Today> {
        Box::pin(async move { self.today_data() })
    }

    fn get_today_team<'a>(&'a self) -> Fut<'a, TodayTeam> {
        Box::pin(async move { self.today_team_data() })
    }

    fn list_statement_packages<'a>(
        &'a self,
        chart_id: &'a str,
    ) -> Fut<'a, Vec<StatementPackage>> {
        Box::pin(async move { self.statement_packages_data(chart_id) })
    }

    fn prepare_tax_entry<'a>(
        &'a self,
        input: &'a TaxEntryPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxEntry> {
        Box::pin(async move { self.prepare_tax_entry_record(input, key) })
    }

    fn decide_tax_entry<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        Box::pin(async move {
            self.decide_tax_entry_record(id, approve, expected_version, reason, key)
        })
    }

    fn prepare_tax_correction<'a>(
        &'a self,
        entry_id: &'a str,
        input: &'a TaxCorrectionPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxCorrection> {
        Box::pin(async move { self.prepare_tax_correction_record(entry_id, input, key) })
    }

    fn decide_tax_correction<'a>(
        &'a self,
        id: &'a str,
        approve: bool,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxCorrection> {
        Box::pin(async move {
            self.decide_tax_correction_record(id, approve, expected_version, reason, key)
        })
    }

    fn prepare_tax_package<'a>(
        &'a self,
        input: &'a TaxPackagePrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedTaxPackage> {
        Box::pin(async move { self.prepare_tax_package_record(input, key) })
    }

    fn approve_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        Box::pin(async move {
            self.tax_package_decision(id, "approve", expected_version, reason, key)
        })
    }

    fn export_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ExportedTaxPackage> {
        Box::pin(async move { self.export_tax_package_record(id, expected_version, reason, key) })
    }

    fn supersede_tax_package<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        Box::pin(async move {
            self.tax_package_decision(id, "supersede", expected_version, reason, key)
        })
    }

    fn file_tax_package<'a>(
        &'a self,
        id: &'a str,
        input: &'a TaxFilingInput,
        key: &'a str,
    ) -> Fut<'a, DecidedTax> {
        Box::pin(async move { self.file_tax_package_record(id, input, key) })
    }

    fn get_collection_workspace<'a>(
        &'a self,
        as_of: Option<&'a str>,
        invoice_cursor: Option<&'a str>,
        case_cursor: Option<&'a str>,
    ) -> Fut<'a, CollectionWorkspace> {
        Box::pin(async move {
            self.collection_workspace_data(as_of, invoice_cursor, case_cursor)
        })
    }

    fn get_cash_forecast<'a>(
        &'a self,
        chart_id: &'a str,
        as_of: Option<&'a str>,
    ) -> Fut<'a, CashForecast> {
        Box::pin(async move { self.cash_forecast_data(chart_id, as_of) })
    }

    fn prepare_collection<'a>(
        &'a self,
        input: &'a CollectionPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedCollection> {
        Box::pin(async move { self.prepare_collection_record(input, key) })
    }

    fn revise_collection<'a>(
        &'a self,
        id: &'a str,
        input: &'a CollectionReviseInput,
        key: &'a str,
    ) -> Fut<'a, RevisedCollection> {
        Box::pin(async move { self.revise_collection_record(id, input, key) })
    }

    fn decide_collection<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedCollection> {
        Box::pin(async move {
            self.decide_collection_record(id, action, expected_version, reason, key)
        })
    }

    fn get_bank_automation_workspace<'a>(
        &'a self,
        chart: Option<&'a str>,
        q: Option<&'a str>,
        cash_query: Option<&'a str>,
        bank_cursor: Option<&'a str>,
        cash_cursor: Option<&'a str>,
        group_cursor: Option<&'a str>,
    ) -> Fut<'a, BankAutomationWorkspace> {
        Box::pin(async move {
            self.bank_automation_workspace_data(
                chart,
                q,
                cash_query,
                bank_cursor,
                cash_cursor,
                group_cursor,
            )
        })
    }

    fn create_bank_csv_mapping<'a>(
        &'a self,
        input: &'a BankCsvMappingInput,
        key: &'a str,
    ) -> Fut<'a, CreatedBankCsvMapping> {
        Box::pin(async move { self.create_bank_csv_mapping_record(input, key) })
    }

    fn import_bank_csv<'a>(
        &'a self,
        input: &'a BankCsvImportInput,
        key: &'a str,
    ) -> Fut<'a, ImportedBankCsv> {
        Box::pin(async move { self.import_bank_csv_record(input, key) })
    }

    fn propose_bank_match_group<'a>(
        &'a self,
        input: &'a BankMatchGroupInput,
        key: &'a str,
    ) -> Fut<'a, ProposedBankMatchGroup> {
        Box::pin(async move { self.propose_bank_match_group_record(input, key) })
    }

    fn decide_bank_match_group<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBankMatchGroup> {
        Box::pin(async move {
            self.decide_bank_match_group_record(id, action, expected_version, reason, key)
        })
    }

    fn get_business_contract_workspace<'a>(
        &'a self,
    ) -> Fut<'a, BusinessContractWorkspace> {
        Box::pin(async move { self.business_contract_workspace_data() })
    }

    fn prepare_business_contract<'a>(
        &'a self,
        input: &'a BusinessContractPrepareInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessContract> {
        Box::pin(async move { self.prepare_business_contract_record(input, key) })
    }

    fn decide_business_contract<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBusinessContract> {
        Box::pin(async move {
            self.decide_business_contract_record(id, action, expected_version, reason, key)
        })
    }

    fn bill_business_contract<'a>(
        &'a self,
        id: &'a str,
        input: &'a BusinessBillInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessBill> {
        Box::pin(async move { self.bill_business_contract_record(id, input, key) })
    }

    fn get_sales_invoice_list<'a>(
        &'a self,
        filters: &'a SalesListFilters,
    ) -> Fut<'a, SalesInvoiceListData> {
        Box::pin(async move { self.sales_invoice_list_data(filters) })
    }

    fn create_sales_invoice<'a>(
        &'a self,
        input: &'a SalesInvoiceCreateInput,
        key: &'a str,
    ) -> Fut<'a, CreatedSalesInvoice> {
        Box::pin(async move { self.create_sales_invoice_record(input, key) })
    }

    fn get_sales_defaults_workspace<'a>(
        &'a self,
    ) -> Fut<'a, SalesDefaultsWorkspaceData> {
        Box::pin(async move { self.sales_defaults_workspace_data() })
    }

    fn prepare_sales_defaults<'a>(
        &'a self,
        input: &'a SalesDefaultsPrepareInput,
        key: &'a str,
    ) -> Fut<'a, SalesDefaultsOutcome> {
        Box::pin(async move { self.prepare_sales_defaults_record(input, key) })
    }

    fn decide_sales_defaults<'a>(
        &'a self,
        id: &'a str,
        input: &'a SalesDefaultsDecideInput,
        key: &'a str,
    ) -> Fut<'a, SalesDefaultsOutcome> {
        Box::pin(async move { self.decide_sales_defaults_record(id, input, key) })
    }

    fn get_sales_receipt<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SalesReceiptDetail>> {
        Box::pin(async move { self.sales_receipt_data(id) })
    }

    fn export_sales_receipt<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<SalesReceiptExportData>> {
        Box::pin(async move { self.sales_receipt_export_data(id) })
    }

    fn issue_sales_receipt<'a>(
        &'a self,
        payment_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, IssuedSalesReceipt> {
        Box::pin(async move { self.issue_sales_receipt_record(payment_id, key) })
    }

    fn prepare_business_bill_revision<'a>(
        &'a self,
        bill_id: &'a str,
        input: &'a BusinessBillRevisionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBusinessBill> {
        Box::pin(async move { self.prepare_business_bill_revision_record(bill_id, input, key) })
    }

    fn prepare_business_bill_correction<'a>(
        &'a self,
        bill_id: &'a str,
        input: &'a BusinessBillCorrectionInput,
        key: &'a str,
    ) -> Fut<'a, PreparedBillingCorrection> {
        Box::pin(async move { self.prepare_business_bill_correction_record(bill_id, input, key) })
    }

    fn decide_business_bill_correction<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, DecidedBillingCorrection> {
        Box::pin(async move {
            self.decide_business_bill_correction_record(id, action, expected_version, reason, key)
        })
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

    fn get_accrual_schedule_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, AccrualScheduleDetailOutcome> {
        Box::pin(async move { self.accrual_schedule_detail(id) })
    }

    fn get_accrual_run_detail<'a>(&'a self, id: &'a str) -> Fut<'a, AccrualRunDetailOutcome> {
        Box::pin(async move { self.accrual_run_detail(id) })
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

    fn payment_create_input() -> PaymentCreateInput {
        PaymentCreateInput {
            party_id: Some("party-1".to_owned()),
            kind: "payment".to_owned(),
            payment_number: "PAY-1".to_owned(),
            payment_date: "2026-01-15".to_owned(),
            currency: "thb".to_owned(),
            amount: "25.50".to_owned(),
            bank_account: Some("bank-1".to_owned()),
            settlement_invoice_id: None,
            correction_payment_id: None,
        }
    }

    #[test]
    fn payment_create_validates_server_rules() {
        assert!(validate_payment_create(&payment_create_input()).is_ok());
        let mut refund = payment_create_input();
        refund.kind = "refund".to_owned();
        assert!(
            validate_payment_create(&refund)
                .unwrap_err()
                .contains("Refunds tab")
        );
        let mut bad_kind = payment_create_input();
        bad_kind.kind = "transfer".to_owned();
        assert!(validate_payment_create(&bad_kind).is_err());
        let mut bad_date = payment_create_input();
        bad_date.payment_date = "2026-02-30".to_owned();
        assert!(validate_payment_create(&bad_date).is_err());
        let mut bad_currency = payment_create_input();
        bad_currency.currency = "TH".to_owned();
        assert!(validate_payment_create(&bad_currency).is_err());
        let mut zero = payment_create_input();
        zero.amount = "0.00".to_owned();
        assert!(validate_payment_create(&zero).is_err());
        let mut negative = payment_create_input();
        negative.amount = "-1".to_owned();
        assert!(validate_payment_create(&negative).is_err());
        let mut scale = payment_create_input();
        scale.amount = "1.234".to_owned();
        assert!(validate_payment_create(&scale).is_err());
        let mut trailing = payment_create_input();
        trailing.amount = "1.230".to_owned();
        assert!(validate_payment_create(&trailing).is_ok());
        let mut no_party = payment_create_input();
        no_party.party_id = None;
        assert!(validate_payment_create(&no_party).is_err());
        let mut no_bank = payment_create_input();
        no_bank.bank_account = Some("  ".to_owned());
        assert!(validate_payment_create(&no_bank).is_err());
        let mut long_settlement = payment_create_input();
        long_settlement.settlement_invoice_id = Some("x".repeat(129));
        assert!(validate_payment_create(&long_settlement).is_err());
        let mut no_number = payment_create_input();
        no_number.payment_number = String::new();
        assert!(validate_payment_create(&no_number).is_err());
    }

    #[test]
    fn payment_create_body_and_key_are_exact() {
        let mut input = payment_create_input();
        input.settlement_invoice_id = Some("inv-1".to_owned());
        assert_eq!(
            payment_create_body(&input).expect("body"),
            r#"{"amount":"25.50","bankAccount":"bank-1","currency":"THB","kind":"payment","partyId":"party-1","paymentDate":"2026-01-15","paymentNumber":"PAY-1","settlementInvoiceId":"inv-1"}"#
        );
        assert_eq!(
            payment_create_body(&payment_create_input()).expect("body"),
            r#"{"amount":"25.50","bankAccount":"bank-1","currency":"THB","kind":"payment","partyId":"party-1","paymentDate":"2026-01-15","paymentNumber":"PAY-1"}"#
        );
        let key = payment_create_key("0123456789abcdef0123456789abcdef").expect("key");
        assert!(valid_command_key(&key));
        assert_eq!(payment_create_key("short"), None);
        assert_eq!(payment_create_amount_minor("1.230"), Some(123));
        assert_eq!(payment_create_amount_minor("1.234"), None);
        assert_eq!(payment_create_amount_minor("-1"), None);
        assert_eq!(payment_create_amount_minor("0"), Some(0));
    }

    #[test]
    fn created_payment_parser_requires_draft_shape() {
        let body = r#"{"data":{"id":"pay-1","amount":"25.50","outstanding":"25.50","status":"draft","version":1,"settlementInvoiceId":"inv-1"},"context":{}}"#;
        let created = created_payment_of(&data(body)).expect("created");
        assert_eq!(created.id, "pay-1");
        assert_eq!(created.settlement_invoice_id.as_deref(), Some("inv-1"));
        assert_eq!(created.correction_payment_id, None);
        let approved = r#"{"data":{"id":"pay-1","amount":"25.50","outstanding":"25.50","status":"approved","version":1},"context":{}}"#;
        assert!(created_payment_of(&data(approved)).is_err());
        let bad_amount = r#"{"data":{"id":"pay-1","amount":"0.00","outstanding":"0.00","status":"draft","version":1},"context":{}}"#;
        assert!(created_payment_of(&data(bad_amount)).is_err());
        let bad_version = r#"{"data":{"id":"pay-1","amount":"25.50","outstanding":"25.50","status":"draft","version":0},"context":{}}"#;
        assert!(created_payment_of(&data(bad_version)).is_err());
        let missing = r#"{"data":{"amount":"25.50","outstanding":"25.50","status":"draft","version":1},"context":{}}"#;
        assert!(created_payment_of(&data(missing)).is_err());
    }

    #[test]
    fn create_payment_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"pay-1","amount":"25.50","outstanding":"25.50","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = payment_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_payment(&payment_create_input(), &key)).expect("created");
        assert_eq!(created.id, "pay-1");
        assert_eq!(created.status, "draft");
        assert_eq!(created.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/payments"));
        assert_eq!(
            calls[0].1,
            r#"{"amount":"25.50","bankAccount":"bank-1","currency":"THB","kind":"payment","partyId":"party-1","paymentDate":"2026-01-15","paymentNumber":"PAY-1"}"#
        );
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn create_payment_rejects_bad_input_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"pay-1","amount":"25.50","outstanding":"25.50","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let mut input = payment_create_input();
        input.amount = "0".to_owned();
        let key = payment_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.create_payment(&input, &key)).expect_err("zero amount");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
    }

    fn expense_create_input() -> ExpenseCreateInput {
        ExpenseCreateInput {
            request_kind: "expense".to_owned(),
            person_id: None,
            expense_date: Some("2026-01-05".to_owned()),
            merchant: Some("Cafe".to_owned()),
            receipt_reference: None,
            business_purpose: "Team lunch".to_owned(),
            currency: Some("thb".to_owned()),
            amount: "250.00".to_owned(),
            tax: None,
            category_account_id: None,
            payee_party_id: None,
        }
    }

    #[test]
    fn expense_create_validates_server_rules() {
        assert!(validate_expense_create(&expense_create_input()).is_ok());
        let mut bad_kind = expense_create_input();
        bad_kind.request_kind = "transfer".to_owned();
        assert!(validate_expense_create(&bad_kind).is_err());
        let mut bad_date = expense_create_input();
        bad_date.expense_date = Some("2026-02-30".to_owned());
        assert!(validate_expense_create(&bad_date).is_err());
        let mut bad_currency = expense_create_input();
        bad_currency.currency = Some("TH".to_owned());
        assert!(validate_expense_create(&bad_currency).is_err());
        let mut zero = expense_create_input();
        zero.amount = "0.00".to_owned();
        assert!(validate_expense_create(&zero).is_err());
        let mut negative = expense_create_input();
        negative.amount = "-1".to_owned();
        assert!(validate_expense_create(&negative).is_err());
        let mut scale = expense_create_input();
        scale.amount = "1.234".to_owned();
        assert!(validate_expense_create(&scale).is_err());
        let mut bad_tax = expense_create_input();
        bad_tax.tax = Some("1.234".to_owned());
        assert!(validate_expense_create(&bad_tax).is_err());
        let mut long_merchant = expense_create_input();
        long_merchant.merchant = Some("x".repeat(201));
        assert!(validate_expense_create(&long_merchant).is_err());
        let mut long_receipt = expense_create_input();
        long_receipt.receipt_reference = Some("x".repeat(101));
        assert!(validate_expense_create(&long_receipt).is_err());
        let mut long_payee = expense_create_input();
        long_payee.payee_party_id = Some("x".repeat(161));
        assert!(validate_expense_create(&long_payee).is_err());
        let mut long_purpose = expense_create_input();
        long_purpose.business_purpose = "x".repeat(2001);
        assert!(validate_expense_create(&long_purpose).is_err());
        let mut blank_kind = expense_create_input();
        blank_kind.request_kind = String::new();
        assert!(validate_expense_create(&blank_kind).is_ok());
    }

    #[test]
    fn expense_create_body_is_exact() {
        assert_eq!(
            expense_create_body(&expense_create_input()).expect("body"),
            r#"{"amount":"250.00","businessPurpose":"Team lunch","currency":"THB","expenseDate":"2026-01-05","merchant":"Cafe","requestKind":"expense"}"#
        );
        let mut full = expense_create_input();
        full.person_id = Some("person-1".to_owned());
        full.receipt_reference = Some("RCPT-1".to_owned());
        full.tax = Some("12.50".to_owned());
        full.category_account_id = Some("acct-6100".to_owned());
        full.payee_party_id = Some("party-9".to_owned());
        assert_eq!(
            expense_create_body(&full).expect("body"),
            r#"{"amount":"250.00","businessPurpose":"Team lunch","categoryAccountId":"acct-6100","currency":"THB","expenseDate":"2026-01-05","merchant":"Cafe","payeePartyId":"party-9","personId":"person-1","receiptReference":"RCPT-1","requestKind":"expense","tax":"12.50"}"#
        );
        let mut minimal = expense_create_input();
        minimal.request_kind = String::new();
        minimal.expense_date = None;
        minimal.merchant = None;
        minimal.currency = None;
        minimal.amount = String::new();
        assert_eq!(
            expense_create_body(&minimal).expect("body"),
            r#"{"businessPurpose":"Team lunch"}"#
        );
    }

    #[test]
    fn created_expense_parser_requires_draft_shape() {
        let body = r#"{"data":{"id":"expense-1","status":"draft","stage":"draft","version":1},"context":{}}"#;
        let created = created_expense_of(&data(body)).expect("created");
        assert_eq!(created.id, "expense-1");
        assert_eq!(created.stage.as_deref(), Some("draft"));
        let no_stage = r#"{"data":{"id":"expense-1","status":"draft","version":1},"context":{}}"#;
        assert_eq!(
            created_expense_of(&data(no_stage)).expect("created").stage,
            None
        );
        let approved = r#"{"data":{"id":"expense-1","status":"approved","stage":"draft","version":1},"context":{}}"#;
        assert!(created_expense_of(&data(approved)).is_err());
        let wrong_stage = r#"{"data":{"id":"expense-1","status":"draft","stage":"payment","version":1},"context":{}}"#;
        assert!(created_expense_of(&data(wrong_stage)).is_err());
        let bad_version = r#"{"data":{"id":"expense-1","status":"draft","stage":"draft","version":0},"context":{}}"#;
        assert!(created_expense_of(&data(bad_version)).is_err());
        let missing = r#"{"data":{"status":"draft","stage":"draft","version":1},"context":{}}"#;
        assert!(created_expense_of(&data(missing)).is_err());
    }

    #[test]
    fn create_expense_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"expense-1","status":"draft","stage":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        )
        .with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context"),
        )
        .with_context_user("u-1");
        let key = "expense-create-0123456789abcdef";
        let created = run(port.create_expense(&expense_create_input(), key)).expect("created");
        assert_eq!(created.id, "expense-1");
        assert_eq!(created.status, "draft");
        assert_eq!(created.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/holdings/acme/expenses"), "{}", calls[0].0);
        assert!(!calls[0].0.contains("/finance/"), "{}", calls[0].0);
        assert_eq!(
            calls[0].1,
            r#"{"amount":"250.00","businessPurpose":"Team lunch","currency":"THB","expenseDate":"2026-01-05","merchant":"Cafe","requestKind":"expense"}"#
        );
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn create_expense_rejects_bad_key_and_input_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"expense-1","status":"draft","stage":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let bad_key = run(port.create_expense(&expense_create_input(), "short"))
            .expect_err("bad key");
        assert!(matches!(bad_key, FinanceError::Invalid(_)), "{bad_key}");
        let mut input = expense_create_input();
        input.amount = "0".to_owned();
        let err = run(port.create_expense(&input, "expense-create-0123456789abcdef"))
            .expect_err("zero amount");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn create_expense_transport_failure_is_unknown_outcome() {
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 201,
                body: String::new(),
            },
        )
        .with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context"),
        )
        .with_context_user("u-1");
        let err = run(port.create_expense(&expense_create_input(), "expense-create-0123456789abcdef"))
            .expect_err("transport failure");
        assert!(
            matches!(&err, FinanceError::Unavailable(message) if message.contains("outcome unknown") && message.contains("same idempotency key")),
            "{err}"
        );
    }

    fn fixed_asset_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "asset_number": "FA-1",
            "name": "Delivery van",
            "account_id": "acct-cost",
            "depreciation_account_id": "acct-accum",
            "depreciation_expense_account_id": "acct-expense",
            "currency": "THB",
            "cost_minor": 120000,
            "residual_minor": 10000,
            "useful_life_months": 60,
            "in_service_date": "2026-01-01",
            "accumulated_depreciation_minor": 0,
            "activation_journal_id": null,
            "status": "draft",
            "created_by": "user-1",
            "version": 1
        })
    }

    fn fixed_asset_create_input() -> FixedAssetCreateInput {
        FixedAssetCreateInput {
            asset_number: "FA-1".to_owned(),
            name: "Delivery van".to_owned(),
            account_id: "acct-cost".to_owned(),
            depreciation_account_id: Some("acct-accum".to_owned()),
            depreciation_expense_account_id: Some("acct-expense".to_owned()),
            currency: "thb".to_owned(),
            cost: "1200.00".to_owned(),
            residual: "100.00".to_owned(),
            useful_life_months: 60,
            in_service_date: "2026-01-01".to_owned(),
        }
    }

    #[test]
    fn fixed_asset_create_validates_server_rules() {
        assert!(validate_fixed_asset_create(&fixed_asset_create_input()).is_ok());
        let mut no_number = fixed_asset_create_input();
        no_number.asset_number = "  ".to_owned();
        assert!(validate_fixed_asset_create(&no_number).is_err());
        let mut long_name = fixed_asset_create_input();
        long_name.name = "x".repeat(201);
        assert!(validate_fixed_asset_create(&long_name).is_err());
        let mut same_accum = fixed_asset_create_input();
        same_accum.depreciation_account_id = Some("acct-cost".to_owned());
        assert!(validate_fixed_asset_create(&same_accum).is_err());
        let mut same_expense = fixed_asset_create_input();
        same_expense.depreciation_expense_account_id = Some("acct-accum".to_owned());
        assert!(validate_fixed_asset_create(&same_expense).is_err());
        let mut bad_currency = fixed_asset_create_input();
        bad_currency.currency = "TH".to_owned();
        assert!(validate_fixed_asset_create(&bad_currency).is_err());
        let mut zero_cost = fixed_asset_create_input();
        zero_cost.cost = "0.00".to_owned();
        assert!(validate_fixed_asset_create(&zero_cost).is_err());
        let mut scale = fixed_asset_create_input();
        scale.cost = "1.234".to_owned();
        assert!(validate_fixed_asset_create(&scale).is_err());
        let mut residual_over = fixed_asset_create_input();
        residual_over.residual = "1200.01".to_owned();
        assert!(validate_fixed_asset_create(&residual_over).is_err());
        let mut life = fixed_asset_create_input();
        life.useful_life_months = 1201;
        assert!(validate_fixed_asset_create(&life).is_err());
        let mut bad_date = fixed_asset_create_input();
        bad_date.in_service_date = "2026-02-30".to_owned();
        assert!(validate_fixed_asset_create(&bad_date).is_err());
        let mut no_accounts = fixed_asset_create_input();
        no_accounts.depreciation_account_id = None;
        no_accounts.depreciation_expense_account_id = None;
        assert!(validate_fixed_asset_create(&no_accounts).is_ok());
    }

    #[test]
    fn fixed_asset_bodies_and_keys_are_exact() {
        assert_eq!(
            fixed_asset_create_body(&fixed_asset_create_input()).expect("body"),
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","inServiceDate":"2026-01-01","name":"Delivery van","residual":"100.00","usefulLifeMonths":60}"#
        );
        let edit = FixedAssetEditInput {
            create: fixed_asset_create_input(),
            expected_version: 2,
            reason: "Correct the van name".to_owned(),
        };
        assert_eq!(
            fixed_asset_edit_body(&edit).expect("body"),
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","expectedVersion":2,"inServiceDate":"2026-01-01","name":"Delivery van","reason":"Correct the van name","residual":"100.00","usefulLifeMonths":60}"#
        );
        assert_eq!(
            fixed_asset_decision_body(3, "  Abandon this draft  ").expect("body"),
            r#"{"expectedVersion":3,"reason":"Abandon this draft"}"#
        );
        assert!(fixed_asset_decision_body(0, "Abandon this draft").is_err());
        assert!(fixed_asset_decision_body(3, "no").is_err());
        let activate = FixedAssetActivateInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-01-01".to_owned(),
            offset_account_id: "acct-offset".to_owned(),
            evidence_ref: "Invoice INV-9 reviewed".to_owned(),
        };
        assert_eq!(
            fixed_asset_activate_body(&activate).expect("body"),
            r#"{"entryDate":"2026-01-01","evidenceRef":"Invoice INV-9 reviewed","expectedVersion":1,"offsetAccountId":"acct-offset","periodId":"period-1"}"#
        );
        let disposal = FixedAssetDisposalInput {
            expected_version: 4,
            period_id: "period-2".to_owned(),
            entry_date: "2026-06-01".to_owned(),
            proceeds: "10.00".to_owned(),
            proceeds_account_id: None,
            gain_account_id: "acct-gain".to_owned(),
            loss_account_id: "acct-loss".to_owned(),
            evidence_ref: "Scrap certificate 7".to_owned(),
        };
        assert!(fixed_asset_disposal_body(&disposal).is_err());
        let mut zero_proceeds = disposal.clone();
        zero_proceeds.proceeds = "0".to_owned();
        assert_eq!(
            fixed_asset_disposal_body(&zero_proceeds).expect("body"),
            r#"{"entryDate":"2026-06-01","evidenceRef":"Scrap certificate 7","expectedVersion":4,"gainAccountId":"acct-gain","lossAccountId":"acct-loss","periodId":"period-2","proceeds":"0"}"#
        );
        for key in [
            fixed_asset_create_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_edit_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_cancel_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_activate_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_depreciate_key("0123456789abcdef0123456789abcdef"),
            fixed_disposal_prepare_key("0123456789abcdef0123456789abcdef"),
            fixed_disposal_decision_key(true, "0123456789abcdef0123456789abcdef"),
            fixed_disposal_decision_key(false, "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(fixed_asset_create_key("short"), None);
        assert_eq!(fixed_disposal_decision_key(true, "short"), None);
    }

    #[test]
    fn fixed_asset_parser_requires_row_shape() {
        let asset = fixed_asset_of(&fixed_asset_row("asset-1")).expect("asset");
        assert_eq!(asset.asset_number, "FA-1");
        assert_eq!(asset.cost_minor, 120000);
        assert_eq!(asset.depreciation_account_id.as_deref(), Some("acct-accum"));
        assert_eq!(asset.activation_journal_id, None);
        assert_eq!(asset.created_by.as_deref(), Some("user-1"));
        let mut bad_status = fixed_asset_row("asset-1");
        bad_status["status"] = Value::String("sold".to_owned());
        assert!(fixed_asset_of(&bad_status).is_none());
        let mut no_version = fixed_asset_row("asset-1");
        no_version.as_object_mut().expect("object").remove("version");
        assert!(fixed_asset_of(&no_version).is_none());
        let mut bad_date = fixed_asset_row("asset-1");
        bad_date["in_service_date"] = Value::String("2026-13-01".to_owned());
        assert!(fixed_asset_of(&bad_date).is_none());
        let written = written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"draft","version":1,"cost":"1200.00"}),
            true,
            0,
        )
        .expect("written");
        assert_eq!(written.cost, "1200.00");
        assert!(written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"in_service","version":1,"cost":"1200.00"}),
            true,
            0,
        )
        .is_err());
        assert!(written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"draft","version":3,"cost":"1200.00"}),
            false,
            1,
        )
        .is_err());
    }

    #[test]
    fn create_fixed_asset_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"cost":"1200.00","id":"asset-1","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = fixed_asset_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created =
            run(port.create_fixed_asset(&fixed_asset_create_input(), &key)).expect("created");
        assert_eq!(created.id, "asset-1");
        assert_eq!(created.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/assets"));
        assert_eq!(
            calls[0].1,
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","inServiceDate":"2026-01-01","name":"Delivery van","residual":"100.00","usefulLifeMonths":60}"#
        );
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn cancel_fixed_asset_rejects_bad_reason_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"ASSET_NOT_DRAFT","message":"Only drafts cancel."},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = fixed_asset_cancel_key("0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.cancel_fixed_asset("asset-1", 1, "no", &key)).expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
        let decided = run(port.cancel_fixed_asset(
            "asset-1",
            1,
            "Abandon this draft",
            &key,
        ));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Only drafts cancel.".to_owned())
        );
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/assets/asset-1/cancel"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Abandon this draft"}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn list_fixed_assets_parses_bare_array_with_access() {
        let body = serde_json::json!({
            "data": [fixed_asset_row("asset-1"), fixed_asset_row("asset-2")],
            "context": {"permissions": ["finance.read", "finance.write"], "role": "accountant"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let page = run(port.list_fixed_assets()).expect("page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].id, "asset-2");
        assert!(page.access.can_write());
        assert_eq!(page.access.role.as_deref(), Some("accountant"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/assets"));
    }

    #[test]
    fn financial_report_parses_amounts_and_trial_rows() {
        let body = serde_json::json!({
            "data": {
                "dates": {"startDate": "2026-01-01", "endDate": "2026-01-31"},
                "balanceSheet": {"assets": "1000.00", "liabilities": "250.00", "equity": "750.00", "recordedEquity": "700.00", "unclosedProfit": "50.00"},
                "profitAndLoss": {"revenue": "50.00", "expenses": "0.00", "otherIncome": "0.00", "otherExpenses": "0.00", "netProfit": "50.00"},
                "trialBalance": [
                    {"id": "acct-cash", "code": "1000", "name": "Cash", "category": "asset", "debit": "100000", "credit": "0", "balance": "100000"},
                    {"id": "acct-sales", "code": "4000", "name": "Sales", "category": "revenue", "debit": "0", "credit": "5000", "balance": "-5000"}
                ]
            },
            "context": {"permissions": ["finance.read"], "role": "accountant"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let report = run(port.get_financial_report(
            Some("chart-1"),
            None,
            Some("2026-01-01"),
            Some("2026-01-31"),
        ))
        .expect("report");
        assert_eq!(report.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(report.end_date.as_deref(), Some("2026-01-31"));
        assert_eq!(report.balance_sheet.assets, "1000.00");
        assert_eq!(report.balance_sheet.unclosed_profit, "50.00");
        assert_eq!(report.profit_and_loss.net_profit, "50.00");
        assert_eq!(report.trial_balance.len(), 2);
        assert_eq!(report.trial_balance[0].code, "1000");
        assert_eq!(report.trial_balance[0].balance_minor, 100_000);
        assert_eq!(report.trial_balance[1].balance_minor, -5_000);
        assert!(report.access.read && !report.access.can_write());
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/finance/reports?chart=chart-1"), "{}", calls[0]);
        assert!(calls[0].contains("startDate=2026-01-01"), "{}", calls[0]);
        assert!(calls[0].contains("endDate=2026-01-31"), "{}", calls[0]);
    }

    #[test]
    fn financial_report_rejects_malformed_rows() {
        let bad_trial = r#"{"data":{"dates":{"startDate":null,"endDate":null},"balanceSheet":{"assets":"0.00","liabilities":"0.00","equity":"0.00","recordedEquity":"0.00","unclosedProfit":"0.00"},"profitAndLoss":{"revenue":"0.00","expenses":"0.00","otherIncome":"0.00","otherExpenses":"0.00","netProfit":"0.00"},"trialBalance":[{"code":"1000","name":"Cash","category":"asset","debit":"soon","credit":"0","balance":"0"}]},"context":{}}"#;
        assert!(financial_report_of(&data(bad_trial), Access::default()).is_err());
        let bad_amount = r#"{"data":{"dates":{"startDate":null,"endDate":null},"balanceSheet":{"assets":"1,000.00","liabilities":"0.00","equity":"0.00","recordedEquity":"0.00","unclosedProfit":"0.00"},"profitAndLoss":{"revenue":"0.00","expenses":"0.00","otherIncome":"0.00","otherExpenses":"0.00","netProfit":"0.00"},"trialBalance":[]},"context":{}}"#;
        assert!(financial_report_of(&data(bad_amount), Access::default()).is_err());
        let missing = r#"{"data":{"dates":{"startDate":null,"endDate":null},"trialBalance":[]},"context":{}}"#;
        assert!(financial_report_of(&data(missing), Access::default()).is_err());
    }

    #[test]
    fn today_parses_attention_and_calls_today_route() {
        let body = serde_json::json!({
            "data": {
                "canApprove": true,
                "canPay": false,
                "canPrepare": true,
                "currency": "THB",
                "totalAttention": 5,
                "attention": [
                    {"id": "receivable-overdue", "label": "Overdue receivables", "description": "Follow up collection", "count": 2, "amountMinor": null, "currency": null, "amounts": [{"currency": "THB", "amountMinor": 10000}, {"currency": "USD", "amountMinor": 20000}], "href": "finance/invoices?kind=receivable&queue=open", "tone": "urgent"},
                    {"id": "invoice-review", "label": "Documents to review", "description": "Review before approval", "count": 3, "amountMinor": null, "currency": "THB", "href": "finance/invoices?status=draft", "tone": "attention"}
                ]
            },
            "context": {"permissions": ["finance.read", "finance.write", "finance.approve"], "role": "accountant"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let today = run(port.get_today()).expect("today");
        assert!(today.can_approve && today.can_prepare && !today.can_pay);
        assert_eq!(today.currency.as_deref(), Some("THB"));
        assert_eq!(today.total_attention, 5);
        assert_eq!(today.attention.len(), 2);
        assert_eq!(today.attention[0].amounts.len(), 2);
        assert_eq!(today.attention[0].amounts[1].currency, "USD");
        assert_eq!(today.attention[0].amount_minor, None);
        assert_eq!(today.attention[1].currency.as_deref(), Some("THB"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/finance/today"), "{}", calls[0]);
    }

    #[test]
    fn today_rejects_malformed_rows() {
        let bad_tone = r#"{"data":{"canApprove":false,"canPay":false,"canPrepare":false,"currency":null,"totalAttention":1,"attention":[{"id":"x","label":"X","description":"d","count":1,"amountMinor":null,"currency":null,"href":"finance/bank","tone":"loud"}]}}"#;
        assert!(today_of(&data(bad_tone)).is_err());
        let negative = r#"{"data":{"canApprove":false,"canPay":false,"canPrepare":false,"currency":null,"totalAttention":0,"attention":[{"id":"x","label":"X","description":"d","count":-1,"amountMinor":null,"currency":null,"href":"finance/bank","tone":"normal"}]}}"#;
        assert!(today_of(&data(negative)).is_err());
        let mismatch = r#"{"data":{"canApprove":false,"canPay":false,"canPrepare":false,"currency":null,"totalAttention":9,"attention":[{"id":"x","label":"X","description":"d","count":1,"amountMinor":null,"currency":null,"href":"finance/bank","tone":"normal"}]}}"#;
        assert!(today_of(&data(mismatch)).is_err());
        let missing_flag = r#"{"data":{"canPay":false,"canPrepare":false,"currency":null,"totalAttention":0,"attention":[]}}"#;
        assert!(today_of(&data(missing_flag)).is_err());
    }

    #[test]
    fn today_team_parses_team_filter_and_calls_work_route() {
        let body = serde_json::json!({
            "data": {
                "items": [
                    {"id": "inv-1", "type": "invoice", "queue": "todo", "canAct": true, "actionKind": null, "relationships": ["team"], "updatedAt": 200, "sourceId": "inv-1", "href": "finance/invoices/inv-1"},
                    {"id": "j-1", "type": "journal", "queue": "waiting", "canAct": null, "actionKind": "work", "relationships": [], "updatedAt": 300, "sourceId": null, "href": "finance/accounting/j-1", "category": "setup", "setupReason": "Chart required"},
                    {"id": "inv-1", "type": "invoice", "queue": "todo", "canAct": false, "actionKind": "approval", "relationships": ["assigned", "team"], "updatedAt": 100, "sourceId": "inv-1", "href": "finance/invoices/inv-1"},
                    {"id": "exp-1", "type": "expense", "queue": "todo", "canAct": true, "actionKind": null, "relationships": ["assigned"], "updatedAt": 400, "sourceId": null, "href": "expenses/exp-1"},
                    {"id": "rf-1", "type": "refund", "queue": "completed", "canAct": null, "actionKind": null, "relationships": ["team"], "updatedAt": 500, "sourceId": null, "href": "finance/refunds/rf-1"},
                    {"id": "t-1", "type": "support_ticket", "queue": "todo", "canAct": true, "actionKind": null, "relationships": ["team"], "updatedAt": 600, "sourceId": null, "href": "support/t-1"}
                ],
                "unavailableSources": ["refunds"]
            },
            "context": {"companyId": "co-a", "holdingId": "hold-1", "userId": "u-1", "assignmentId": "asg-a", "revision": 1, "expiresAt": 9}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let port = port.with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context"),
        );
        let team = run(port.get_today_team()).expect("team");
        assert_eq!(team.items.len(), 2);
        assert_eq!(team.items[0].id, "j-1");
        assert_eq!(team.items[0].category.as_deref(), Some("setup"));
        assert_eq!(team.items[0].setup_reason.as_deref(), Some("Chart required"));
        assert_eq!(team.items[1].id, "inv-1");
        assert_eq!(team.items[1].can_act, Some(true));
        assert_eq!(team.items[1].source_id.as_deref(), Some("inv-1"));
        assert_eq!(team.unavailable_sources, vec!["refunds".to_owned()]);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].contains("/work/native-snapshot"), "{}", calls[0]);
    }

    #[test]
    fn today_team_rejects_wrong_company_and_malformed_rows() {
        let body = |company: &str, queue: &str| {
            serde_json::json!({
                "data": {
                    "items": [
                        {"id": "inv-1", "type": "invoice", "queue": queue, "canAct": true, "actionKind": null, "relationships": ["team"], "updatedAt": 1, "sourceId": null, "href": "finance/invoices/inv-1"}
                    ],
                    "unavailableSources": []
                },
                "context": {"companyId": company}
            })
            .to_string()
        };
        let (port, _seen) = get_port(vec![reply(&body("co-b", "todo"))]);
        let port = port.with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context"),
        );
        assert_eq!(
            run(port.get_today_team()).expect_err("wrong company"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        assert!(matches!(
            today_team_of(&body("co-a", "later"), Some("co-a")),
            Err(FinanceError::Unavailable(_))
        ));
        assert!(matches!(
            today_team_of(&body("co-a", "todo"), None),
            Err(FinanceError::Unavailable(_))
        ));
        let no_context = r#"{"data":{"items":[],"unavailableSources":[]}}"#;
        assert!(today_team_of(no_context, Some("co-a")).is_err());
    }

    #[test]
    fn statement_packages_parses_rows_and_calls_reporting_route() {
        let body = serde_json::json!({
            "data": {
                "packages": [
                    {"id": "pkg-2", "start_date": "2026-01-01", "end_date": "2026-01-31", "comparative_start_date": "2025-01-01", "comparative_end_date": "2025-01-31", "edition": 2, "previous_package_id": "pkg-1", "status": "draft", "version": 3, "prepared_by": "user-1", "reviewed_by": null, "source_fingerprint": "abc", "created_at": "2026-02-01T00:00:00Z"},
                    {"id": "pkg-1", "start_date": "2025-01-01", "end_date": "2025-01-31", "comparative_start_date": "2024-01-01", "comparative_end_date": "2024-01-31", "edition": 1, "previous_package_id": null, "status": "issued", "version": 2, "prepared_by": "user-1", "reviewed_by": "user-2", "source_fingerprint": "def", "created_at": "2025-02-01T00:00:00Z"}
                ],
                "closings": [],
                "accounts": []
            },
            "context": {"permissions": ["finance.read"], "role": "accountant"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let packages = run(port.list_statement_packages("chart-1")).expect("packages");
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].id, "pkg-2");
        assert_eq!(packages[0].edition, 2);
        assert_eq!(packages[0].previous_package_id.as_deref(), Some("pkg-1"));
        assert_eq!(packages[0].version, 3);
        assert_eq!(packages[1].status, "issued");
        assert_eq!(packages[1].previous_package_id, None);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/statement-packages?chartId=chart-1"), "{}", calls[0]);
    }

    #[test]
    fn statement_packages_rejects_malformed_rows() {
        let bad_status = r#"{"data":{"packages":[{"id":"pkg-1","start_date":"2026-01-01","end_date":"2026-01-31","comparative_start_date":"2025-01-01","comparative_end_date":"2025-01-31","edition":1,"previous_package_id":null,"status":"posted","version":1,"prepared_by":"user-1"}]},"context":{}}"#;
        assert!(statement_packages_of(&data(bad_status)).is_err());
        let bad_date = r#"{"data":{"packages":[{"id":"pkg-1","start_date":"Jan 2026","end_date":"2026-01-31","comparative_start_date":"2025-01-01","comparative_end_date":"2025-01-31","edition":1,"previous_package_id":null,"status":"draft","version":1,"prepared_by":"user-1"}]},"context":{}}"#;
        assert!(statement_packages_of(&data(bad_date)).is_err());
        let missing = r#"{"data":{"closings":[],"accounts":[]},"context":{}}"#;
        assert!(statement_packages_of(&data(missing)).is_err());
    }

    #[test]
    fn fixed_asset_detail_parses_history_and_viewer() {
        let body = serde_json::json!({
            "data": {
                "asset": fixed_asset_row("asset-1"),
                "events": [{"id":"ev-1","event_type":"created","asset_version":1,"actor_id":"user-1"}],
                "depreciations": [],
                "disposals": [{"id":"disp-1","status":"draft","proceeds_minor":0,"proceeds_account_id":null,"journal_id":null,"entry_date":"2026-06-01","created_by":"user-2","version":1}]
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let detail = run(port.get_fixed_asset_detail("asset-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.asset.id, "asset-1");
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].event_type, "created");
        assert_eq!(detail.disposals.len(), 1);
        assert_eq!(detail.disposals[0].created_by, "user-2");
        assert_eq!(detail.viewer_id.as_deref(), Some("user-9"));
        assert!(detail.access.read);
        assert!(!detail.access.can_write());
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/assets/asset-1"));
    }

    fn instrument_content_json(kind: &str, principal: Option<&str>) -> String {
        let mut value = serde_json::json!({
            "kind": kind,
            "number": "LN-1",
            "name": "Van loan",
            "chartId": "chart-1",
            "currency": "THB",
            "startDate": "2026-01-01",
            "months": 12,
            "annualRateBps": 600,
            "payment": "100.00",
            "bankAccountId": "acct-bank",
            "liabilityAccountId": "acct-liab",
            "interestAccountId": "acct-int",
            "dimensions": {"branch": "hq"},
            "reason": "Finance the delivery van"
        });
        if let Some(text) = principal {
            value["principal"] = Value::String(text.to_owned());
        }
        if kind == "lease" {
            value["rightOfUseAccountId"] = Value::String("acct-rou".to_owned());
            value["accumulatedAccountId"] = Value::String("acct-accum".to_owned());
            value["depreciationAccountId"] = Value::String("acct-depr".to_owned());
        }
        value.to_string()
    }

    fn instrument_schedule_json() -> String {
        serde_json::json!({
            "policy": "test",
            "principal": "1100.00",
            "rows": [
                {"ordinal": 1, "dueDate": "2026-02-01", "opening": "1100.00", "payment": "100.00", "interest": "5.50", "principal": "94.50", "closing": "1005.50", "depreciation": "0.00"},
                {"ordinal": 2, "dueDate": "2026-03-01", "opening": "1005.50", "payment": "100.00", "interest": "5.03", "principal": "94.97", "closing": "910.53", "depreciation": "0.00"}
            ]
        })
        .to_string()
    }

    fn instrument_edition_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "root_id": "root-1",
            "parent_id": null,
            "kind": "loan",
            "number": "LN-1",
            "name": "Van loan",
            "chart_id": "chart-1",
            "edition": 1,
            "version": version,
            "status": status,
            "content_json": instrument_content_json("loan", Some("1100.00")),
            "schedule_json": instrument_schedule_json(),
            "activation_journal_id": null,
            "prepared_by": "user-1",
            "reviewed_by": null,
            "reason": "Finance the delivery van"
        })
    }

    fn instrument_run_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "instrument_id": "inst-1",
            "bank_transaction_id": "bank-1",
            "kind": "payment",
            "ordinal": 1,
            "version": version,
            "status": status,
            "input_json": serde_json::json!({
                "expectedVersion": 2,
                "kind": "payment",
                "periodId": "period-1",
                "entryDate": "2026-02-01",
                "bankTransactionId": "bank-1",
                "bankVersion": 3,
                "reason": "February repayment"
            }).to_string(),
            "result_json": serde_json::json!({
                "ordinal": 1, "dueDate": "2026-02-01", "opening": "1100.00",
                "payment": "100.00", "interest": "5.50", "principal": "94.50",
                "closing": "1005.50", "depreciation": "0.00"
            }).to_string(),
            "journal_id": null,
            "reversal_journal_id": null,
            "prepared_by": "user-2",
            "reviewed_by": null
        })
    }

    fn instrument_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "editions": [instrument_edition_row("inst-1", "active", 2)],
                "runs": [instrument_run_row("run-1", "draft", 1)],
                "accounts": [
                    {"id":"acct-bank","chart_id":"chart-1","code":"1010","name":"Bank","currency":"THB","category":"asset","control_kind":"bank","chart_name":"Main chart"},
                    {"id":"acct-liab","chart_id":"chart-1","code":"2510","name":"Loan","currency":"THB","category":"liability","control_kind":"none","chart_name":"Main chart"}
                ],
                "periods": [
                    {"id":"period-1","name":"2026-02","start_date":"2026-02-01","end_date":"2026-02-28"}
                ],
                "bank": [
                    {"id":"bank-1","version":3,"amount_minor":-10000,"currency":"THB","transaction_date":"2026-02-01","external_id":"TX-1","bank_account":"acct-bank"}
                ]
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    fn instrument_loan_input() -> InstrumentPrepareInput {
        InstrumentPrepareInput {
            kind: "loan".to_owned(),
            number: "LN-1".to_owned(),
            name: "Van loan".to_owned(),
            chart_id: "chart-1".to_owned(),
            currency: "thb".to_owned(),
            start_date: "2026-01-01".to_owned(),
            first_due_date: None,
            months: 12,
            annual_rate_bps: 600,
            payment: "100.00".to_owned(),
            principal: Some("1100.00".to_owned()),
            bank_account_id: "acct-bank".to_owned(),
            liability_account_id: "acct-liab".to_owned(),
            interest_account_id: "acct-int".to_owned(),
            right_of_use_account_id: None,
            accumulated_account_id: None,
            depreciation_account_id: None,
            dimensions: vec![("branch".to_owned(), "hq".to_owned())],
            reason: "Finance the delivery van".to_owned(),
            period_id: "period-1".to_owned(),
            parent_id: None,
            parent_version: None,
            bank_transaction_id: Some("bank-1".to_owned()),
            bank_version: Some(3),
        }
    }

    #[test]
    fn instrument_prepare_validates_server_rules() {
        assert!(validate_instrument_prepare(&instrument_loan_input()).is_ok());
        let mut lease = instrument_loan_input();
        lease.kind = "lease".to_owned();
        lease.principal = None;
        lease.bank_transaction_id = None;
        lease.bank_version = None;
        assert!(validate_instrument_prepare(&lease).is_err());
        lease.right_of_use_account_id = Some("acct-rou".to_owned());
        lease.accumulated_account_id = Some("acct-accum".to_owned());
        lease.depreciation_account_id = Some("acct-depr".to_owned());
        assert!(validate_instrument_prepare(&lease).is_ok());
        let mut no_principal = instrument_loan_input();
        no_principal.principal = None;
        assert!(validate_instrument_prepare(&no_principal).is_err());
        let mut no_bank = instrument_loan_input();
        no_bank.bank_transaction_id = None;
        assert!(validate_instrument_prepare(&no_bank).is_err());
        let mut scale = instrument_loan_input();
        scale.payment = "100.001".to_owned();
        assert!(validate_instrument_prepare(&scale).is_err());
        let mut zero = instrument_loan_input();
        zero.payment = "0".to_owned();
        assert!(validate_instrument_prepare(&zero).is_err());
        let mut due = instrument_loan_input();
        due.first_due_date = Some("2026-01-01".to_owned());
        assert!(validate_instrument_prepare(&due).is_err());
        let mut dup = instrument_loan_input();
        dup.dimensions = vec![
            ("branch".to_owned(), "hq".to_owned()),
            ("branch".to_owned(), "north".to_owned()),
        ];
        assert!(validate_instrument_prepare(&dup).is_err());
        let mut months = instrument_loan_input();
        months.months = 241;
        assert!(validate_instrument_prepare(&months).is_err());
        let mut rate = instrument_loan_input();
        rate.annual_rate_bps = 100_001;
        assert!(validate_instrument_prepare(&rate).is_err());
    }

    #[test]
    fn instrument_bodies_and_keys_are_exact() {
        assert_eq!(
            instrument_prepare_body(&instrument_loan_input()).expect("body"),
            r#"{"annualRateBps":600,"bankAccountId":"acct-bank","bankTransactionId":"bank-1","bankVersion":3,"chartId":"chart-1","currency":"THB","dimensions":{"branch":"hq"},"interestAccountId":"acct-int","kind":"loan","liabilityAccountId":"acct-liab","months":12,"name":"Van loan","number":"LN-1","payment":"100.00","periodId":"period-1","principal":"1100.00","reason":"Finance the delivery van","startDate":"2026-01-01"}"#
        );
        assert_eq!(
            instrument_decision_body(2, "  Terms checked against the agreement  ").expect("body"),
            r#"{"expectedVersion":2,"reason":"Terms checked against the agreement"}"#
        );
        let run = InstrumentRunPrepareInput {
            expected_version: 2,
            kind: "payment".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            bank_transaction_id: "bank-1".to_owned(),
            bank_version: 3,
            reason: "February repayment".to_owned(),
        };
        assert_eq!(
            instrument_run_body(&run).expect("body"),
            r#"{"bankTransactionId":"bank-1","bankVersion":3,"entryDate":"2026-02-01","expectedVersion":2,"kind":"payment","periodId":"period-1","reason":"February repayment"}"#
        );
        assert!(instrument_run_body(&InstrumentRunPrepareInput {
            bank_version: 0,
            ..run.clone()
        })
        .is_err());
        let reverse = InstrumentReverseInput {
            expected_version: 2,
            reason: "Wrong bank debit matched".to_owned(),
            period_id: "period-2".to_owned(),
            entry_date: "2026-02-03".to_owned(),
        };
        assert_eq!(
            instrument_reverse_body(&reverse).expect("body"),
            r#"{"entryDate":"2026-02-03","expectedVersion":2,"periodId":"period-2","reason":"Wrong bank debit matched"}"#
        );
        for key in [
            instrument_prepare_key("0123456789abcdef0123456789abcdef"),
            instrument_decision_key(true, "0123456789abcdef0123456789abcdef"),
            instrument_decision_key(false, "0123456789abcdef0123456789abcdef"),
            instrument_run_prepare_key("0123456789abcdef0123456789abcdef"),
            instrument_run_decision_key(true, "0123456789abcdef0123456789abcdef"),
            instrument_run_decision_key(false, "0123456789abcdef0123456789abcdef"),
            instrument_reverse_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(instrument_prepare_key("short"), None);
        assert_eq!(instrument_reverse_key("short"), None);
    }

    #[test]
    fn instrument_workspace_parses_editions_runs_options() {
        let (port, seen) = get_port(vec![reply(&instrument_workspace_body())]);
        let ws = run(port.get_instrument_workspace()).expect("workspace");
        assert_eq!(ws.editions.len(), 1);
        let edition = &ws.editions[0];
        assert_eq!(edition.status, "active");
        assert_eq!(edition.schedule.principal, "1100.00");
        assert_eq!(edition.schedule.rows.len(), 2);
        assert_eq!(edition.schedule.rows[1].closing, "910.53");
        assert_eq!(edition.content.dimensions, vec![("branch".to_owned(), "hq".to_owned())]);
        assert_eq!(edition.content.principal.as_deref(), Some("1100.00"));
        assert_eq!(ws.runs.len(), 1);
        assert_eq!(ws.runs[0].result.principal, "94.50");
        assert_eq!(ws.runs[0].bank_version, 3);
        assert_eq!(ws.accounts.len(), 2);
        assert_eq!(ws.accounts[0].control_kind, "bank");
        assert_eq!(ws.periods[0].id, "period-1");
        assert_eq!(ws.bank[0].amount_minor, -10000);
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        assert!(ws.access.can_write());
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/instruments"));
    }

    #[test]
    fn instrument_workspace_rejects_malformed_rows() {
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["editions"][0]["schedule_json"] =
            Value::String(r#"{"principal":"0","rows":[]}"#.to_owned());
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("malformed"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["runs"][0]["status"] = Value::String("pending".to_owned());
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("malformed run"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["editions"][0]["content_json"] =
            Value::String(instrument_content_json("lease", None));
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("kind mismatch"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
    }

    #[test]
    fn prepare_instrument_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"inst-1","principal":"1100.00","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = instrument_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_instrument(&instrument_loan_input(), &key)).expect("prepared");
        assert_eq!(prepared.id, "inst-1");
        assert_eq!(prepared.principal, "1100.00");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/instruments"));
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn decide_instrument_rejects_bad_reason_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"Another approver must review."},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = instrument_decision_key(true, "0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.decide_instrument("inst-1", true, 1, "no", &key)).expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
        let decided = run(port.decide_instrument("inst-1", true, 1, "Terms checked", &key));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Another approver must review.".to_owned())
        );
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/instruments/inst-1/approve"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Terms checked"}"#);
        assert_eq!(calls[0].2, key);
    }

    fn tax_entry_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "chart_id": "chart-1",
            "source_type": "invoice",
            "source_id": "inv-1",
            "source_version": 2,
            "direction": "output",
            "document_date": "2026-02-01",
            "accounting_date": "2026-02-01",
            "tax_point_date": "2026-02-01",
            "claim_month": "2026-02",
            "document_reference": "INV-1",
            "treatment": "standard",
            "deductible_bps": 10000,
            "taxable_minor": 100000,
            "tax_minor": 7000,
            "deductible_minor": 0,
            "status": status,
            "version": version,
            "prepared_by": "user-1",
            "reviewed_by": null,
            "review_reason": null,
            "correction_id": null,
            "replaces_entry_id": null,
            "original_entry_id": null,
            "evidence_json": serde_json::json!({
                "facts": {
                    "legalBasis": "Revenue Code section 82",
                    "taxPointEvidence": "Delivered on 1 Feb",
                    "documentEvidence": "Original tax invoice held"
                }
            }).to_string()
        })
    }

    fn tax_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "chartId": "chart-1",
                "filingMonth": "2026-02",
                "profiles": [
                    {"statutory_chart_id": "chart-1", "effective_date": "2026-01-01", "status": "approved"}
                ],
                "entries": [tax_entry_row("entry-1", "prepared", 1)],
                "candidates": [
                    {"id":"inv-2","version":1,"invoice_number":"INV-2","invoice_date":"2026-02-02","kind":"receivable","subtotal_minor":50000,"tax_minor":3500,"accounting_date":"2026-02-02","party_name":"Acme Co","source_type":"invoice"}
                ],
                "packages": [
                    {"id":"pkg-1","filing_kind":"original","filing_month":"2026-02","chart_id":"chart-1","status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"approved_by":null,"review_reason":null,"filing_reference":null,"export_hash":null,"original_package_id":null,"evidence_json": serde_json::json!({"reason":"Monthly PP30 preparation"}).to_string()}
                ],
                "corrections": [
                    {"id":"corr-1","chart_id":"chart-1","root_entry_id":"entry-0","family_source_id":"inv-0","reason":"Correct the claim month","status":"prepared","version":1,"prepared_by":"user-2","reviewed_by":null,"review_reason":null}
                ],
                "reconciliation": {
                    "rows": [
                        {"id":"acct-vat","direction":"output","code":"2150","name":"VAT output","ledger_minor":7000,"register_minor":7000}
                    ],
                    "missing": 0,
                    "pendingCorrections": 0,
                    "ready": true
                }
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    fn tax_entry_input() -> TaxEntryPrepareInput {
        TaxEntryPrepareInput {
            source_type: "invoice".to_owned(),
            source_id: "inv-2".to_owned(),
            expected_source_version: 1,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-02".to_owned(),
            document_reference: "INV-2".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Original tax invoice held".to_owned(),
        }
    }

    #[test]
    fn tax_entry_validates_server_rules() {
        assert!(validate_tax_entry(&tax_entry_input()).is_ok());
        let mut short = tax_entry_input();
        short.legal_basis = "short".to_owned();
        assert!(validate_tax_entry(&short).is_err());
        let mut month = tax_entry_input();
        month.claim_month = "2026-13".to_owned();
        assert!(validate_tax_entry(&month).is_err());
        let mut bps = tax_entry_input();
        bps.deductible_bps = 10001;
        assert!(validate_tax_entry(&bps).is_err());
        let mut long_ref = tax_entry_input();
        long_ref.document_reference = "x".repeat(201);
        assert!(validate_tax_entry(&long_ref).is_err());
        assert!(validate_tax_review(1, "short").is_err());
        assert!(validate_tax_review(1, "A sufficiently long review reason").is_ok());
        assert!(validate_tax_review(0, "A sufficiently long review reason").is_err());
        let correction = TaxCorrectionPrepareInput {
            expected_entry_version: 2,
            expected_source_version: 3,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-03".to_owned(),
            document_reference: "INV-2 corrected".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Corrected invoice held".to_owned(),
            reason: "Correct the claim month".to_owned(),
        };
        assert!(validate_tax_correction(&correction).is_ok());
        let mut bad = correction.clone();
        bad.reason = "short".to_owned();
        assert!(validate_tax_correction(&bad).is_err());
        let package = TaxPackagePrepareInput {
            chart_id: "chart-1".to_owned(),
            filing_month: "2026-02".to_owned(),
            filing_kind: "original".to_owned(),
            original_package_id: None,
            reason: "Monthly PP30 preparation".to_owned(),
        };
        assert!(validate_tax_package(&package).is_ok());
        let mut bad_month = package.clone();
        bad_month.filing_month = "2026-2".to_owned();
        assert!(validate_tax_package(&bad_month).is_err());
    }

    #[test]
    fn tax_bodies_and_keys_are_exact() {
        assert_eq!(
            tax_entry_body(&tax_entry_input()).expect("body"),
            r#"{"claimMonth":"2026-02","deductibleBps":10000,"documentEvidence":"Original tax invoice held","documentReference":"INV-2","expectedSourceVersion":1,"legalBasis":"Revenue Code section 82","sourceId":"inv-2","sourceType":"invoice","taxPointDate":"2026-02-02","taxPointEvidence":"Delivered on 2 Feb","treatment":"standard"}"#
        );
        assert_eq!(
            tax_review_body(1, "  Checked against the tax invoice  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Checked against the tax invoice"}"#
        );
        let correction = TaxCorrectionPrepareInput {
            expected_entry_version: 2,
            expected_source_version: 3,
            tax_point_date: "2026-02-02".to_owned(),
            claim_month: "2026-03".to_owned(),
            document_reference: "INV-2 corrected".to_owned(),
            treatment: "standard".to_owned(),
            deductible_bps: 10000,
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 2 Feb".to_owned(),
            document_evidence: "Corrected invoice held".to_owned(),
            reason: "Correct the claim month".to_owned(),
        };
        assert_eq!(
            tax_correction_body(&correction).expect("body"),
            r#"{"claimMonth":"2026-03","deductibleBps":10000,"documentEvidence":"Corrected invoice held","documentReference":"INV-2 corrected","expectedEntryVersion":2,"expectedSourceVersion":3,"legalBasis":"Revenue Code section 82","reason":"Correct the claim month","taxPointDate":"2026-02-02","taxPointEvidence":"Delivered on 2 Feb","treatment":"standard"}"#
        );
        let package = TaxPackagePrepareInput {
            chart_id: "chart-1".to_owned(),
            filing_month: "2026-02".to_owned(),
            filing_kind: "additional".to_owned(),
            original_package_id: Some("pkg-0".to_owned()),
            reason: "Monthly PP30 preparation".to_owned(),
        };
        assert_eq!(
            tax_package_body(&package).expect("body"),
            r#"{"chartId":"chart-1","filingKind":"additional","filingMonth":"2026-02","originalPackageId":"pkg-0","reason":"Monthly PP30 preparation"}"#
        );
        let filing = TaxFilingInput {
            expected_version: 4,
            reason: "Filed through the RD portal".to_owned(),
            filing_reference: "RD-2026-88".to_owned(),
            filed_date: "2026-03-15".to_owned(),
            receipt_evidence: "Portal receipt archived".to_owned(),
        };
        assert_eq!(
            tax_filing_body(&filing).expect("body"),
            r#"{"expectedVersion":4,"filedDate":"2026-03-15","filingReference":"RD-2026-88","reason":"Filed through the RD portal","receiptEvidence":"Portal receipt archived"}"#
        );
        for key in [
            tax_entry_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_entry_decision_key(true, "0123456789abcdef0123456789abcdef"),
            tax_entry_decision_key(false, "0123456789abcdef0123456789abcdef"),
            tax_correction_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_correction_decision_key(true, "0123456789abcdef0123456789abcdef"),
            tax_package_prepare_key("0123456789abcdef0123456789abcdef"),
            tax_package_approve_key("0123456789abcdef0123456789abcdef"),
            tax_package_export_key("0123456789abcdef0123456789abcdef"),
            tax_package_supersede_key("0123456789abcdef0123456789abcdef"),
            tax_package_file_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(tax_entry_prepare_key("short"), None);
        assert_eq!(tax_package_file_key("short"), None);
    }

    #[test]
    fn tax_workspace_parses_register() {
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let ws = run(port.get_tax_workspace(None, None)).expect("workspace");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert_eq!(ws.profiles.len(), 1);
        assert_eq!(ws.entries.len(), 1);
        assert_eq!(ws.entries[0].evidence.legal_basis, "Revenue Code section 82");
        assert_eq!(ws.entries[0].tax_minor, 7000);
        assert_eq!(ws.candidates.len(), 1);
        assert_eq!(ws.candidates[0].document_number, "INV-2");
        assert_eq!(ws.candidates[0].party_name, "Acme Co");
        assert_eq!(ws.packages[0].reason.as_deref(), Some("Monthly PP30 preparation"));
        assert_eq!(ws.corrections[0].root_entry_id, "entry-0");
        let recon = ws.reconciliation.expect("recon");
        assert!(recon.ready);
        assert_eq!(recon.rows[0].code, "2150");
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/tax-register"));
    }

    #[test]
    fn tax_workspace_query_and_detail_not_found() {
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let _ws = run(port.get_tax_workspace(Some("chart-1"), Some("2026-02"))).expect("ws");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/tax-register?chartId=chart-1&filingMonth=2026-02"));
        let (port, _seen) = get_port(vec![err_reply(404, "TAX_ENTRY_NOT_FOUND", "Not found.")]);
        assert_eq!(run(port.get_tax_entry_detail("entry-9")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "VAT_PACKAGE_NOT_FOUND", "Not found.")]);
        assert_eq!(run(port.get_tax_package_detail("pkg-9")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert_eq!(
            run(port.get_tax_correction_detail("corr-9")).expect_err("generic"),
            FinanceError::NotFound
        );
    }

    #[test]
    fn tax_workspace_binds_requested_chart_and_month() {
        let (port, _seen) = get_port(vec![reply(&tax_workspace_body())]);
        let ws = run(port.get_tax_workspace(Some("chart-1"), Some("2026-02")))
            .expect("matching workspace");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert_eq!(ws.entries.len(), 1);
        let (port, _seen) = get_port(vec![reply(&tax_workspace_body())]);
        let ws = run(port.get_tax_workspace(Some("chart-1"), None))
            .expect("unspecified month keeps server default");
        assert_eq!(ws.filing_month, "2026-02");
        let (port, seen) = get_port(vec![reply(&tax_workspace_body())]);
        let ws = run(port.get_tax_workspace(Some("  "), Some("")))
            .expect("blank selectors keep server defaults");
        assert_eq!(ws.chart_id, "chart-1");
        assert_eq!(ws.filing_month, "2026-02");
        assert!(seen.lock().expect("lock")[0].ends_with("/finance/tax-register"));
        let (port, _seen) = get_port(vec![reply(&tax_workspace_body())]);
        assert_eq!(
            run(port.get_tax_workspace(Some("chart-1"), Some("2026-03")))
                .expect_err("mismatched month"),
            FinanceError::Unavailable("malformed tax register".into())
        );
        let (port, _seen) = get_port(vec![reply(&tax_workspace_body())]);
        assert_eq!(
            run(port.get_tax_workspace(Some("chart-2"), Some("2026-02")))
                .expect_err("mismatched chart"),
            FinanceError::Unavailable("malformed tax register".into())
        );
    }

    #[test]
    fn tax_entry_detail_parses_history_and_source_version() {
        let body = serde_json::json!({
            "data": {
                "entry": tax_entry_row("entry-1", "approved", 2),
                "history": [tax_entry_row("entry-0", "approved", 1), tax_entry_row("entry-1", "approved", 2)],
                "currentId": "entry-1",
                "currentSourceVersion": 3
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let (port, _seen) = get_port(vec![reply(&body)]);
        let detail = run(port.get_tax_entry_detail("entry-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.entry.id, "entry-1");
        assert_eq!(detail.history.len(), 2);
        assert_eq!(detail.current_id.as_deref(), Some("entry-1"));
        assert_eq!(detail.current_source_version, Some(3));
        assert!(detail.access.read);
        assert!(!detail.access.can_write());
    }

    #[test]
    fn prepare_tax_entry_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"deductibleMinor":3500,"id":"entry-9","status":"prepared","taxMinor":3500,"version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = tax_entry_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_tax_entry(&tax_entry_input(), &key)).expect("prepared");
        assert_eq!(prepared.id, "entry-9");
        assert_eq!(prepared.tax_minor, 3500);
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/tax-entries"));
            assert_eq!(calls[0].2, key);
        }
        let mut bad = tax_entry_input();
        bad.legal_basis = "short".to_owned();
        let err = run(port.prepare_tax_entry(&bad, &key)).expect_err("bad");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert_eq!(seen.lock().expect("lock").len(), 1);
    }

    fn collection_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "asOf": "2026-02-10",
                "invoices": [
                    {"id":"inv-1","invoice_number":"INV-1","due_date":"2026-01-01","currency":"THB","outstanding_minor":107000,"version":3,"party_name":"Acme Co"}
                ],
                "cases": [
                    {"id":"case-1","invoice_id":"inv-1","invoice_version":3,"current_invoice_version":3,"as_of_date":"2026-02-10","stage":"overdue_7","amount_minor":107000,"currency":"THB","message":"Please settle invoice INV-1.","status":"draft","version":1,"prepared_by":"user-1","reviewed_by":null,"review_reason":null,"parent_case_id":null,"revision_number":null,"revision_reason":null,"is_current":1}
                ],
                "pages": {
                    "invoices": {"nextCursor": "inv-next", "previousCursor": null},
                    "cases": {"nextCursor": null, "previousCursor": null}
                }
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn collection_workspace_parses_pages() {
        let (port, seen) = get_port(vec![reply(&collection_workspace_body())]);
        let ws = run(port.get_collection_workspace(Some("2026-02-10"), None, None))
            .expect("workspace");
        assert_eq!(ws.as_of, "2026-02-10");
        assert_eq!(ws.invoices[0].invoice_number, "INV-1");
        assert_eq!(ws.invoices[0].outstanding_minor, 107000);
        assert_eq!(ws.cases[0].status, "draft");
        assert!(ws.cases[0].is_current);
        assert_eq!(ws.invoice_page.next_cursor.as_deref(), Some("inv-next"));
        assert_eq!(ws.case_page.next_cursor, None);
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/collection-cases?asOf=2026-02-10"));
    }

    fn bank_automation_workspace_body() -> String {
        let explanation = serde_json::json!({
            "input": {"bankTransactionIds": ["bt-1"], "journalLineIds": ["line-1"], "reason": "Reviewed amount and date"},
            "source": {
                "banks": [{"id": "bt-1", "version": 2, "currency": "THB", "bank_account": "acct-1", "amount_minor": 6000, "transaction_date": "2026-01-15", "match_status": "proposed", "external_id": "M1"}],
                "lines": [{"id": "line-1", "account_id": "acct-1", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "currency": "THB", "status": "posted", "version": 1, "entry_date": "2026-01-15"}],
                "currency": "THB", "account": "acct-1", "hash": "abc"
            }
        })
        .to_string();
        serde_json::json!({
            "data": {
                "mappings": [{"id": "map-1", "name": "Kasikorn", "columns_json": "{}", "created_by": "user-1", "created_at": 1}],
                "groups": [{"id": "g-1", "company_id": "co-1", "currency": "THB", "status": "proposed", "source_hash": "abc", "explanation_json": explanation, "proposed_by": "user-1", "version": 1, "created_at": 1, "updated_at": 1}],
                "suggestions": [{"bankTransactionIds": ["bt-1"], "journalLineIds": ["line-1"], "confidence": "amount_date", "amount": "60.00"}],
                "rows": [{"id": "bt-1", "external_id": "M1", "description": "Transfer in", "transaction_date": "2026-01-15", "amount_minor": 6000, "currency": "THB", "match_status": "unmatched", "version": 2, "bank_account": "acct-1"}],
                "targets": [{"id": "line-1", "account_id": "acct-1", "description": "Transfer in", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "journal_number": "JV-1", "currency": "THB", "entry_date": "2026-01-15"}],
                "suggestionTargets": [{"id": "line-1", "account_id": "acct-1", "description": "Transfer in", "debit_minor": 6000, "credit_minor": 0, "journal_id": "j-1", "journal_number": "JV-1", "currency": "THB", "entry_date": "2026-01-15"}],
                "pages": {
                    "bank": {"nextCursor": "bank-next", "previousCursor": null},
                    "cash": {"nextCursor": null, "previousCursor": null},
                    "groups": {"nextCursor": null, "previousCursor": "g-prev"}
                }
            },
            "context": {"permissions": ["finance.read", "finance.write", "finance.approve"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn bank_automation_workspace_parses_pages() {
        let (port, seen) = get_port(vec![reply(&bank_automation_workspace_body())]);
        let ws = run(port.get_bank_automation_workspace(
            Some("chart-1"),
            Some("transfer"),
            None,
            None,
            Some("cash-2"),
            None,
        ))
        .expect("workspace");
        assert_eq!(ws.mappings[0].name, "Kasikorn");
        assert_eq!(ws.groups[0].status, "proposed");
        assert_eq!(ws.groups[0].reason.as_deref(), Some("Reviewed amount and date"));
        assert_eq!(ws.groups[0].banks[0].external_id, "M1");
        assert_eq!(ws.groups[0].lines[0].debit_minor, 6000);
        assert_eq!(ws.suggestions[0].confidence, "amount_date");
        assert_eq!(ws.rows[0].amount_minor, 6000);
        assert_eq!(ws.targets[0].journal_number, "JV-1");
        assert_eq!(ws.bank_page.next_cursor.as_deref(), Some("bank-next"));
        assert_eq!(ws.group_page.previous_cursor.as_deref(), Some("g-prev"));
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        assert!(ws.access.approve);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with(
            "/finance/bank-match-groups?chart=chart-1&q=transfer&cashCursor=cash-2"
        ));
    }

    #[test]
    fn bank_automation_bodies_and_keys_are_exact() {
        let mapping = BankCsvMappingInput {
            name: " Kasikorn ".to_owned(),
            external_id: " Ref ".to_owned(),
            transaction_date: "Date".to_owned(),
            description: None,
            amount: "Amount".to_owned(),
            currency: None,
            date_format: None,
        };
        assert_eq!(
            bank_csv_mapping_body(&mapping).expect("body"),
            r#"{"columns":{"amount":"Amount","externalId":"Ref","transactionDate":"Date"},"name":"Kasikorn"}"#
        );
        let mut bad = mapping.clone();
        bad.date_format = Some("MM-DD-YYYY".to_owned());
        assert!(bank_csv_mapping_body(&bad).is_err());
        let import = BankCsvImportInput {
            mapping_id: "map-1".to_owned(),
            bank_account_id: "acct-1".to_owned(),
            statement_number: " ST-001 ".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            csv: "Ref,Date,Amount\nM1,2026-01-15,60.00\n".to_owned(),
        };
        assert_eq!(
            bank_csv_import_body(&import).expect("body"),
            "{\"bankAccountId\":\"acct-1\",\"closing\":\"160.00\",\"csv\":\"Ref,Date,Amount\\nM1,2026-01-15,60.00\\n\",\"mappingId\":\"map-1\",\"opening\":\"100.00\",\"statementDate\":\"2026-01-31\",\"statementNumber\":\"ST-001\"}"
        );
        let mut bad_import = import.clone();
        bad_import.opening = "soon".to_owned();
        assert!(bank_csv_import_body(&bad_import).is_err());
        let group = BankMatchGroupInput {
            bank_transaction_ids: vec!["bt-1".to_owned()],
            journal_line_ids: vec!["line-1".to_owned()],
            reason: " Reviewed amount and date ".to_owned(),
        };
        assert_eq!(
            bank_match_group_body(&group).expect("body"),
            r#"{"bankTransactionIds":["bt-1"],"journalLineIds":["line-1"],"reason":"Reviewed amount and date"}"#
        );
        let mut dup = group.clone();
        dup.bank_transaction_ids = vec!["bt-1".to_owned(), "bt-1".to_owned()];
        assert!(bank_match_group_body(&dup).is_err());
        assert_eq!(
            bank_match_decision_body(1, "  Amount checked  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Amount checked"}"#
        );
        assert!(bank_match_decision_body(1, "no").is_err());
        assert!(bank_match_decision_body(0, "Amount checked").is_err());
        for key in [
            bank_csv_mapping_key("0123456789abcdef0123456789abcdef"),
            bank_csv_import_key("0123456789abcdef0123456789abcdef"),
            bank_match_propose_key("0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("confirm", "0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("reverse", "0123456789abcdef0123456789abcdef"),
            bank_match_decide_key("reject", "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(bank_match_decide_key("bogus", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(bank_csv_mapping_key("short"), None);
    }

    #[test]
    fn bank_automation_commands_post_exact_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"map-9"},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let mapping = BankCsvMappingInput {
            name: "Kasikorn".to_owned(),
            external_id: "Ref".to_owned(),
            transaction_date: "Date".to_owned(),
            description: None,
            amount: "Amount".to_owned(),
            currency: None,
            date_format: None,
        };
        let key = bank_csv_mapping_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_bank_csv_mapping(&mapping, &key)).expect("created");
        assert_eq!(created.id, "map-9");
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/bank-csv-mappings"));
            assert_eq!(calls[0].2, key);
        }
        let import_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"stmt-1","status":"imported","version":1,"rows":2,"imported":2,"openingMinor":10000,"closingMinor":16000,"fileHash":"abc"},"context":{}}"#.to_owned(),
                seen: import_seen.clone(),
            },
        );
        let import = BankCsvImportInput {
            mapping_id: "map-1".to_owned(),
            bank_account_id: "acct-1".to_owned(),
            statement_number: "ST-001".to_owned(),
            statement_date: "2026-01-31".to_owned(),
            opening: "100.00".to_owned(),
            closing: "160.00".to_owned(),
            csv: "Ref,Date,Amount\nM1,2026-01-15,60.00\n".to_owned(),
        };
        let key = bank_csv_import_key("0123456789abcdef0123456789abcdef").expect("key");
        let imported = run(port.import_bank_csv(&import, &key)).expect("imported");
        assert_eq!(imported.imported, 2);
        assert_eq!(imported.opening_minor, 10000);
        {
            let calls = import_seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/bank-csv-imports"));
        }
        let propose_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"g-9","status":"proposed","version":1},"context":{}}"#.to_owned(),
                seen: propose_seen.clone(),
            },
        );
        let group = BankMatchGroupInput {
            bank_transaction_ids: vec!["bt-1".to_owned()],
            journal_line_ids: vec!["line-1".to_owned()],
            reason: "Reviewed amount and date".to_owned(),
        };
        let key = bank_match_propose_key("0123456789abcdef0123456789abcdef").expect("key");
        let proposed = run(port.propose_bank_match_group(&group, &key)).expect("proposed");
        assert_eq!(proposed.id, "g-9");
        {
            let calls = propose_seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/bank-match-groups"));
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"g-9","status":"matched","version":2},"context":{}}"#.to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let key = bank_match_decide_key("confirm", "0123456789abcdef0123456789abcdef").expect("key");
        let decided = run(port.decide_bank_match_group("g-9", "confirm", 1, "Amount checked", &key))
            .expect("decided");
        assert_eq!(decided.status, "matched");
        {
            let calls = decide_seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/bank-match-groups/g-9/confirm"));
        }
        let bad_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"g-9","status":"matched","version":7},"context":{}}"#.to_owned(),
                seen: bad_seen.clone(),
            },
        );
        let err = run(port.decide_bank_match_group("g-9", "confirm", 1, "Amount checked", &key))
            .expect_err("mismatch");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    }

    #[test]
    fn cash_forecast_parses_months() {
        let body = serde_json::json!({
            "data": {
                "chartId": "chart-1",
                "asOf": "2026-02-10",
                "currency": "THB",
                "opening": "500.00",
                "basis": "Due dates and recorded amounts.",
                "months": [
                    {"month":"2026-02","movement":"1070.00","closing":"1570.00","invoiceIds":["inv-1"]},
                    {"month":"2026-03","movement":"-200.00","closing":"1370.00","invoiceIds":[]}
                ]
            },
            "context": {"permissions": ["finance.read"]}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let forecast = run(port.get_cash_forecast("chart-1", Some("2026-02-10"))).expect("forecast");
        assert_eq!(forecast.opening, "500.00");
        assert_eq!(forecast.months.len(), 2);
        assert_eq!(forecast.months[0].invoice_ids, vec!["inv-1".to_owned()]);
        assert_eq!(forecast.months[1].movement, "-200.00");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/cash-forecast?chartId=chart-1&asOf=2026-02-10"));
    }

    #[test]
    fn cash_forecast_rejects_wrong_scope_reply() {
        let body = |chart_id: &str, as_of: &str| {
            serde_json::json!({
                "data": {
                    "chartId": chart_id,
                    "asOf": as_of,
                    "currency": "THB",
                    "opening": "500.00",
                    "basis": "Due dates and recorded amounts.",
                    "months": []
                },
                "context": {"permissions": ["finance.read"]}
            })
            .to_string()
        };
        let (port, _) = get_port(vec![reply(&body("chart-2", "2026-02-10"))]);
        let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
            .expect_err("wrong chart");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        let (port, _) = get_port(vec![reply(&body("chart-1", "2026-02-11"))]);
        let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
            .expect_err("wrong as-of");
        assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
        let (port, _) = get_port(vec![reply(&body("chart-1", "2026-02-11"))]);
        let forecast = run(port.get_cash_forecast("chart-1", None)).expect("unscoped as-of");
        assert_eq!(forecast.as_of, "2026-02-11");
    }

    #[test]
    fn collection_bodies_and_keys_are_exact() {
        let prepare = CollectionPrepareInput {
            invoice_id: "inv-1".to_owned(),
            expected_version: 3,
            as_of: "2026-02-10".to_owned(),
            message: None,
        };
        assert_eq!(
            collection_prepare_body(&prepare).expect("body"),
            r#"{"asOf":"2026-02-10","expectedVersion":3,"invoiceId":"inv-1"}"#
        );
        let mut bad = prepare.clone();
        bad.message = Some("no".to_owned());
        assert!(collection_prepare_body(&bad).is_err());
        let revise = CollectionReviseInput {
            expected_version: 1,
            expected_invoice_version: 3,
            as_of: "2026-02-11".to_owned(),
            message: Some("Revised wording here".to_owned()),
            reason: "Correct the amount".to_owned(),
        };
        assert_eq!(
            collection_revise_body(&revise).expect("body"),
            r#"{"asOf":"2026-02-11","expectedInvoiceVersion":3,"expectedVersion":1,"message":"Revised wording here","reason":"Correct the amount"}"#
        );
        assert_eq!(
            collection_decision_body(1, "  Message checked  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Message checked"}"#
        );
        assert!(collection_decision_body(1, "no").is_err());
        for key in [
            collection_prepare_key("0123456789abcdef0123456789abcdef"),
            collection_revise_key("0123456789abcdef0123456789abcdef"),
            collection_decision_key("approve", "0123456789abcdef0123456789abcdef"),
            collection_decision_key("cancel", "0123456789abcdef0123456789abcdef"),
            collection_decision_key("test-deliver", "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(collection_decision_key("bogus", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(collection_prepare_key("short"), None);
    }

    #[test]
    fn prepare_collection_posts_and_decide_rejects_bad_reason() {
        let prepared_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"case-9","message":"Please settle.","stage":"overdue_7","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: prepared_seen.clone(),
            },
        );
        let input = CollectionPrepareInput {
            invoice_id: "inv-1".to_owned(),
            expected_version: 3,
            as_of: "2026-02-10".to_owned(),
            message: None,
        };
        let key = collection_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_collection(&input, &key)).expect("prepared");
        assert_eq!(prepared.id, "case-9");
        assert_eq!(prepared.stage, "overdue_7");
        {
            let calls = prepared_seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/collection-cases"));
            assert_eq!(calls[0].2, key);
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"Another person must approve."},"context":{}}"#
                    .to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let decide_key = collection_decision_key("approve", "0123456789abcdef0123456789abcdef")
            .expect("key");
        let err = run(port.decide_collection("case-1", "approve", 1, "no", &decide_key))
            .expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(decide_seen.lock().expect("lock").is_empty());
        let decided = run(port.decide_collection(
            "case-1",
            "approve",
            1,
            "Message checked",
            &decide_key,
        ));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Another person must approve.".to_owned())
        );
        let calls = decide_seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/collection-cases/case-1/approve"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Message checked"}"#);
        assert_eq!(calls[0].2, decide_key);
    }

    fn business_contract_workspace_body() -> String {
        let content = serde_json::json!({
            "chartId": "chart-1",
            "partyId": "party-1",
            "number": "SVC-1",
            "name": "Monthly support",
            "currency": "THB",
            "startDate": "2026-09-16",
            "endDate": "2026-10-31",
            "reason": "Signed independent service evidence",
            "cycle": "monthly",
            "pricing": {"kind": "flat", "amount": "100.01"},
            "receivableAccountId": "acct-ar",
            "deferredAccountId": "acct-def",
            "taxBps": 700,
            "dimensions": {},
            "obligations": [
                {"key": "support", "name": "Support", "standalonePrice": "100.01", "revenueAccountId": "acct-rev", "mode": "monthly", "milestones": []}
            ]
        })
        .to_string();
        let result = serde_json::json!({
            "serviceFrom": "2026-09-16",
            "serviceTo": "2026-09-30",
            "billingKey": "2026-09",
            "subtotal": "100.01",
            "tax": "7.00",
            "total": "107.01",
            "allocations": [],
            "items": []
        })
        .to_string();
        serde_json::json!({
            "data": {
                "contracts": [
                    {"id":"contract-1","root_id":"contract-1","parent_id":null,"number":"SVC-1","name":"Monthly support","chart_id":"chart-1","party_id":"party-1","start_date":"2026-09-16","end_date":"2026-10-31","edition":1,"version":1,"status":"draft","content_json":content,"source_hash":"hash-1","prepared_by":"user-1","reviewed_by":null,"reason":"Signed independent service evidence"}
                ],
                "bills": [
                    {"id":"bill-1","contract_id":"contract-1","root_id":"contract-1","contract_version":2,"billing_key":"2026-09","service_from":"2026-09-16","service_to":"2026-09-30","invoice_id":"inv-1","invoice_version":1,"source_hash":"bhash","invoice_status":"draft","invoice_number":"INV-1","current_invoice_version":1,"is_current":1,"result_json":result,"input_json":"{\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}","version":1,"created_by":"user-1","no_charge_status":null,"created_at":1}
                ],
                "recognitions": [
                    {"id":"rec-1","billing_run_id":"bill-1","item_key":"support","due_date":"2026-10-31","entry_date":"2026-09-30","period_id":"period-1","amount_minor":1500,"account_id":"acct-rev","status":"draft","version":1,"source_hash":"rhash","journal_id":null,"reversal_journal_id":null,"prepared_by":"user-1","reviewed_by":null,"reason":"Monthly recognition","created_at":1,"updated_at":1}
                ],
                "accounts": [
                    {"id":"acct-ar","chart_id":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","control_kind":"receivable"},
                    {"id":"acct-rev","chart_id":"chart-1","code":"4000","name":"Revenue","category":"revenue","currency":"THB","control_kind":null}
                ],
                "parties": [
                    {"id":"party-1","name":"Acme Co","currency":"THB"}
                ],
                "charts": [
                    {"id":"chart-1","name":"Primary","base_currency":"THB"}
                ],
                "periods": [
                    {"id":"period-1","name":"2026-09","start_date":"2026-09-01","end_date":"2026-09-30"}
                ],
                "corrections": [
                    {"id":"corr-1","billing_run_id":"bill-1","number":"CN-1","entry_date":"2026-09-20","period_id":"period-1","status":"draft","version":1,"prepared_by":"user-1","reviewed_by":null,"reason":"Wrong usage reading","review_reason":null,"credit_journal_id":null,"replacement_bill_id":null,"credited_minor":null,"refund_minor":null}
                ]
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn business_contract_workspace_parses_rows() {
        let (port, seen) = get_port(vec![reply(&business_contract_workspace_body())]);
        let ws = run(port.get_business_contract_workspace()).expect("workspace");
        assert_eq!(ws.contracts.len(), 1);
        assert_eq!(ws.contracts[0].number, "SVC-1");
        assert_eq!(ws.contracts[0].currency, "THB");
        assert_eq!(ws.contracts[0].cycle, "monthly");
        assert_eq!(ws.contracts[0].status, "draft");
        assert_eq!(ws.bills[0].invoice_number.as_deref(), Some("INV-1"));
        assert_eq!(ws.bills[0].subtotal, "100.01");
        assert_eq!(ws.bills[0].version, 1);
        assert_eq!(ws.bills[0].prior_invoice_date, "2026-09-16");
        assert_eq!(ws.corrections[0].number, "CN-1");
        assert!(ws.bills[0].is_current);
        assert_eq!(ws.recognitions[0].amount_minor, 1500);
        assert_eq!(ws.accounts[0].control_kind.as_deref(), Some("receivable"));
        assert_eq!(ws.parties[0].name, "Acme Co");
        assert_eq!(ws.charts[0].base_currency, "THB");
        assert_eq!(ws.periods[0].name, "2026-09");
        assert_eq!(ws.corrections[0].id, "corr-1");
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/business-contracts"));
    }

    fn flat_contract_input() -> BusinessContractPrepareInput {
        BusinessContractPrepareInput {
            chart_id: "chart-1".to_owned(),
            party_id: "party-1".to_owned(),
            number: "SVC-1".to_owned(),
            name: "Monthly support".to_owned(),
            currency: "THB".to_owned(),
            start_date: "2026-09-16".to_owned(),
            end_date: "2026-10-31".to_owned(),
            parent_id: None,
            expected_version: None,
            reason: "Signed independent service evidence".to_owned(),
            cycle: "monthly".to_owned(),
            pricing: ContractPricing {
                kind: "flat".to_owned(),
                amount: Some("100.01".to_owned()),
                tiers: Vec::new(),
            },
            receivable_account_id: "acct-ar".to_owned(),
            deferred_account_id: "acct-def".to_owned(),
            tax_bps: 700,
            tax_code: None,
            tax_account_id: None,
            dimensions: vec![("branch".to_owned(), "main".to_owned())],
            obligations: vec![ContractObligationInput {
                key: "support".to_owned(),
                name: "Support".to_owned(),
                standalone_price: "100.01".to_owned(),
                revenue_account_id: "acct-rev".to_owned(),
                mode: "monthly".to_owned(),
                milestones: Vec::new(),
            }],
        }
    }

    #[test]
    fn business_contract_bodies_and_keys_are_exact() {
        assert_eq!(
            business_contract_prepare_body(&flat_contract_input()).expect("body"),
            r#"{"chartId":"chart-1","currency":"THB","cycle":"monthly","deferredAccountId":"acct-def","dimensions":{"branch":"main"},"endDate":"2026-10-31","name":"Monthly support","number":"SVC-1","obligations":[{"key":"support","milestones":[],"mode":"monthly","name":"Support","revenueAccountId":"acct-rev","standalonePrice":"100.01"}],"partyId":"party-1","pricing":{"amount":"100.01","kind":"flat"},"reason":"Signed independent service evidence","receivableAccountId":"acct-ar","startDate":"2026-09-16","taxBps":700}"#
        );
        let mut tiered = flat_contract_input();
        tiered.pricing = ContractPricing {
            kind: "tier".to_owned(),
            amount: None,
            tiers: vec![
                ContractTierInput { up_to: Some(10), unit_price: "2.00".to_owned() },
                ContractTierInput { up_to: None, unit_price: "1.00".to_owned() },
            ],
        };
        let body = business_contract_prepare_body(&tiered).expect("tier body");
        assert!(body.contains(r#""pricing":{"kind":"tier","tiers":[{"unitPrice":"2.00","upTo":10},{"unitPrice":"1.00","upTo":null}]}"#), "{body}");
        let mut amended = flat_contract_input();
        amended.parent_id = Some("contract-1".to_owned());
        amended.expected_version = Some(2);
        let body = business_contract_prepare_body(&amended).expect("amend body");
        assert!(body.contains(r#""expectedVersion":2"#), "{body}");
        assert!(body.contains(r#""parentId":"contract-1""#), "{body}");
        let mut bad = flat_contract_input();
        bad.reason = "no".to_owned();
        assert!(business_contract_prepare_body(&bad).is_err());
        let mut bad = flat_contract_input();
        bad.end_date = "2026-01-01".to_owned();
        assert!(business_contract_prepare_body(&bad).is_err());
        let bill = BusinessBillInput {
            expected_version: 2,
            month: Some("2026-09".to_owned()),
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            usage_units: 0,
            usage_evidence: String::new(),
        };
        assert_eq!(
            business_bill_body(&bill).expect("bill body"),
            r#"{"dueDate":"2026-09-30","expectedVersion":2,"invoiceDate":"2026-09-16","month":"2026-09","usageEvidence":"","usageUnits":0}"#
        );
        let mut bad_bill = bill.clone();
        bad_bill.usage_units = 3;
        assert!(business_bill_body(&bad_bill).is_err());
        for key in [
            business_contract_prepare_key("0123456789abcdef0123456789abcdef"),
            business_contract_decision_key("approve", "0123456789abcdef0123456789abcdef"),
            business_contract_decision_key("reject", "0123456789abcdef0123456789abcdef"),
            business_contract_decision_key("cancel", "0123456789abcdef0123456789abcdef"),
            business_contract_bill_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(business_contract_decision_key("bogus", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(business_contract_bill_key("short"), None);
    }

    #[test]
    fn contract_csv_parses_obligations_tiers_dimensions() {
        let accounts = vec![ContractAccount {
            id: "acct-rev".to_owned(),
            chart_id: "chart-1".to_owned(),
            code: "4000".to_owned(),
            name: "Revenue".to_owned(),
            category: "revenue".to_owned(),
            currency: "THB".to_owned(),
            control_kind: None,
        }];
        let obligations = parse_contract_obligations(
            "key,name,standalonePrice,revenueAccountCode,mode,milestones\nsupport,\"Support, monthly\",90.00,4000,milestone,2026-10-01:1|2026-11-01:2\ndelivery,Delivery,10.00,4000,point,",
            &accounts,
        )
        .expect("obligations");
        assert_eq!(obligations.len(), 2);
        assert_eq!(obligations[0].name, "Support, monthly");
        assert_eq!(obligations[0].milestones.len(), 2);
        assert_eq!(obligations[0].milestones[1].weight, 2);
        assert_eq!(obligations[1].revenue_account_id, "acct-rev");
        assert!(parse_contract_obligations("key,name,standalonePrice,revenueAccountCode,mode,milestones\nx,X,1.00,9999,point,", &accounts).is_err());
        assert!(contract_csv_rows("a,b\n\"unclosed,2").is_err());
        let tiers = parse_contract_tiers("upTo,unitPrice\n10,2.00\nunlimited,1.00").expect("tiers");
        assert_eq!(tiers[0].up_to, Some(10));
        assert_eq!(tiers[1].up_to, None);
        assert!(parse_contract_tiers("upTo,unitPrice\nmany,1.00").is_err());
        let dimensions = parse_contract_dimensions("branch=main\nproject=alpha\n").expect("dimensions");
        assert_eq!(dimensions, vec![("branch".to_owned(), "main".to_owned()), ("project".to_owned(), "alpha".to_owned())]);
        assert!(parse_contract_dimensions("branch-main").is_err());
        assert!(parse_contract_dimensions("branch=a\nbranch=b").is_err());
    }

    #[test]
    fn business_contract_commands_post_exact_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"edition":1,"id":"contract-9","sourceHash":"hash-9","status":"draft","version":1},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = business_contract_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_business_contract(&flat_contract_input(), &key)).expect("prepared");
        assert_eq!(prepared.id, "contract-9");
        assert_eq!(prepared.edition, 1);
        {
            let calls = seen.lock().expect("lock");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with("/finance/business-contracts"));
            assert_eq!(calls[0].2, key);
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"contract-1","status":"active","version":2},"context":{}}"#.to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let decide_key = business_contract_decision_key("approve", "0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.decide_business_contract("contract-1", "approve", 1, "no", &decide_key)).expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(decide_seen.lock().expect("lock").is_empty());
        let decided = run(port.decide_business_contract("contract-1", "approve", 1, "Agreement checked", &decide_key)).expect("decided");
        assert_eq!(decided.status, "active");
        assert_eq!(decided.version, 2);
        let calls = decide_seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/business-contracts/contract-1/approve"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Agreement checked"}"#);
        assert_eq!(calls[0].2, decide_key);
        drop(calls);
        let bill_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"bill-9","invoiceId":"inv-9","result":{"allocations":[],"billingKey":"2026-09","items":[],"serviceFrom":"2026-09-16","serviceTo":"2026-09-30","subtotal":"100.01","tax":"7.00","total":"107.01"},"sourceHash":"bhash-9","status":"draft"},"context":{}}"#.to_owned(),
                seen: bill_seen.clone(),
            },
        );
        let bill_key = business_contract_bill_key("0123456789abcdef0123456789abcdef").expect("key");
        let bill = BusinessBillInput {
            expected_version: 2,
            month: Some("2026-09".to_owned()),
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            usage_units: 0,
            usage_evidence: String::new(),
        };
        let prepared_bill = run(port.bill_business_contract("contract-1", &bill, &bill_key)).expect("billed");
        assert_eq!(prepared_bill.invoice_id.as_deref(), Some("inv-9"));
        assert_eq!(prepared_bill.total, "107.01");
        let calls = bill_seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/business-contracts/contract-1/bill"));
        assert_eq!(calls[0].2, bill_key);
    }

    fn sales_invoice_list_body() -> String {
        serde_json::json!({
            "data": {
                "query": {"tab":"invoices","q":"","status":"","currency":null,"queue":null},
                "summary": [
                    {"currency":"THB","awaiting_minor":107000,"overdue_minor":107000}
                ],
                "received": [
                    {"currency":"THB","received_minor":50000}
                ],
                "page": {
                    "items": [
                        {"id":"inv-1","company_id":"co-1","party_id":"party-1","kind":"receivable","invoice_number":"INV-1","invoice_date":"2026-09-16","due_date":"2026-09-30","currency":"THB","subtotal_minor":10001,"tax_minor":700,"total_minor":10701,"outstanding_minor":10701,"tax_code":"VAT7","debit_account_id":"acct-ar","credit_account_id":"acct-rev","source_type":null,"source_id":null,"status":"posted","journal_id":"journal-1","version":2,"created_by":"user-1","approved_by":"user-2","posted_at":1,"created_at":1700000000,"updated_at":1700000000,"tax_account_id":"acct-tax","number":"INV-1","date":"2026-09-16","party_name":"Acme Co","page_key":"1700000000"}
                    ],
                    "nextCursor": "page-2",
                    "previousCursor": null,
                    "hasMore": true
                },
                "permissionRequired": null
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn sales_invoice_list_parses_rows_and_metrics() {
        let (port, seen) = get_port(vec![reply(&sales_invoice_list_body())]);
        let filters = SalesListFilters {
            q: Some("acme".to_owned()),
            status: Some("posted".to_owned()),
            queue: Some("overdue".to_owned()),
            ..SalesListFilters::default()
        };
        let list = run(port.get_sales_invoice_list(&filters)).expect("list");
        assert_eq!(list.items.len(), 1);
        assert_eq!(list.items[0].number, "INV-1");
        assert_eq!(list.items[0].party_name, "Acme Co");
        assert_eq!(list.items[0].total_minor, 10701);
        assert_eq!(list.items[0].outstanding_minor, 10701);
        assert_eq!(list.summary[0].awaiting_minor, Some(107000));
        assert_eq!(list.summary[0].overdue_minor, Some(107000));
        assert_eq!(list.received[0].received_minor, Some(50000));
        assert_eq!(list.next_cursor.as_deref(), Some("page-2"));
        assert!(list.has_more);
        assert_eq!(list.access.write, true);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/sales/invoices?tab=invoices&q=acme&status=posted&queue=overdue"), "{}", calls[0]);
    }

    fn sales_defaults_body() -> String {
        serde_json::json!({
            "data": {
                "editions": [
                    {"id":"def-1","company_id":"co-1","chart_id":"chart-1","currency":"THB","receivable_account_id":"acct-ar","revenue_account_id":"acct-rev","tax_account_id":"acct-tax","status":"approved","version":2,"reason":"Approved company sales accounts","created_by":"user-1","reviewed_by":"user-9","created_at":1,"updated_at":2,"review_reason":"Checked against the chart"}
                ],
                "options": {
                    "charts": [{"id":"chart-1","name":"Primary","base_currency":"THB","status":"active"}],
                    "accounts": [{"id":"acct-ar","chart_id":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","status":"active","control_kind":"receivable"}],
                    "parties": [{"id":"party-1","name":"Acme Co","kind":"customer","status":"active"}]
                },
                "usableDefaults": ["def-1"],
                "issues": [{"currency":"USD","message":"No approved sales defaults for USD."}]
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string()
    }

    #[test]
    fn sales_defaults_workspace_parses_options() {
        let (port, seen) = get_port(vec![reply(&sales_defaults_body())]);
        let ws = run(port.get_sales_defaults_workspace()).expect("workspace");
        assert_eq!(ws.editions.len(), 1);
        assert_eq!(ws.editions[0].status, "approved");
        assert_eq!(ws.editions[0].tax_account_id.as_deref(), Some("acct-tax"));
        assert_eq!(ws.charts[0].base_currency, "THB");
        assert_eq!(ws.accounts[0].control_kind.as_deref(), Some("receivable"));
        assert_eq!(ws.parties[0].name, "Acme Co");
        assert_eq!(ws.usable_defaults, vec!["def-1".to_owned()]);
        assert_eq!(ws.issues[0].currency, "USD");
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/sales/defaults"));
    }

    fn sales_create_input() -> SalesInvoiceCreateInput {
        SalesInvoiceCreateInput {
            party_id: "party-1".to_owned(),
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            currency: "THB".to_owned(),
            completion_confirmed: true,
            completion_note: "Delivered on 16 Sep and accepted".to_owned(),
            lines: vec![SalesInvoiceLineInput {
                description: "Support".to_owned(),
                quantity: "1.5".to_owned(),
                unit_price: "100.01".to_owned(),
                tax_bps: 700,
            }],
        }
    }

    #[test]
    fn sales_bodies_and_keys_are_exact() {
        assert_eq!(
            sales_invoice_create_body(&sales_create_input()).expect("body"),
            r#"{"completionConfirmed":true,"completionNote":"Delivered on 16 Sep and accepted","currency":"THB","dueDate":"2026-09-30","invoiceDate":"2026-09-16","lines":[{"description":"Support","quantity":"1.5","taxBps":700,"unitPrice":"100.01"}],"partyId":"party-1"}"#
        );
        let mut bad = sales_create_input();
        bad.completion_confirmed = false;
        assert!(sales_invoice_create_body(&bad).is_err());
        let mut bad = sales_create_input();
        bad.lines[0].quantity = "0".to_owned();
        assert!(sales_invoice_create_body(&bad).is_err());
        let mut bad = sales_create_input();
        bad.lines[0].tax_bps = 10001;
        assert!(sales_invoice_create_body(&bad).is_err());
        let prepare = SalesDefaultsPrepareInput {
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct-ar".to_owned(),
            revenue_account_id: "acct-rev".to_owned(),
            tax_account_id: Some("acct-tax".to_owned()),
            reason: "Approved company sales accounts".to_owned(),
        };
        assert_eq!(
            sales_defaults_prepare_body(&prepare).expect("body"),
            r#"{"chartId":"chart-1","currency":"THB","reason":"Approved company sales accounts","receivableAccountId":"acct-ar","revenueAccountId":"acct-rev","taxAccountId":"acct-tax"}"#
        );
        let mut bad = prepare.clone();
        bad.reason = "short".to_owned();
        assert!(sales_defaults_prepare_body(&bad).is_err());
        let decide = SalesDefaultsDecideInput {
            expected_version: 1,
            action: "approve".to_owned(),
            reason: "Checked against the chart".to_owned(),
        };
        assert_eq!(
            sales_defaults_decide_body(&decide).expect("body"),
            r#"{"action":"approve","expectedVersion":1,"reason":"Checked against the chart"}"#
        );
        for key in [
            sales_invoice_create_key("0123456789abcdef0123456789abcdef"),
            sales_defaults_prepare_key("0123456789abcdef0123456789abcdef"),
            sales_defaults_decision_key("approve", "0123456789abcdef0123456789abcdef"),
            sales_defaults_decision_key("reject", "0123456789abcdef0123456789abcdef"),
            sales_receipt_issue_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(sales_defaults_decision_key("post", "0123456789abcdef0123456789abcdef"), None);
        assert_eq!(sales_receipt_issue_key("short"), None);
    }

    #[test]
    fn sales_receipt_detail_parses_snapshot() {
        let body = serde_json::json!({
            "data": {
                "sha256": "abc123",
                "status": "issued",
                "receipt": {"id":"receipt-1","company_id":"co-1","payment_id":"pay-1","document_number":"RCP-1","receipt_date":"2026-09-20","currency":"THB","amount_minor":10701,"snapshot_json":"{}","export_sha256":"abc123","issued_by":"user-1","issued_at":1700000000,"payment_status":"settled","payment_version":3},
                "snapshot": {"companyName":"Acme Holding","customerName":"Acme Co","customerCode":"CUST-1","documentNumber":"RCP-1","date":"2026-09-20","currency":"THB","amountMinor":10701,"bankReference":"BANK-9","paymentId":"pay-1","journalId":"journal-9","paymentVersion":3,"allocations":[{"invoiceId":"inv-1","invoiceNumber":"INV-1","amountMinor":10701}]}
            },
            "context": {"permissions": ["finance.read"]}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let detail = run(port.get_sales_receipt("receipt-1")).expect("read").expect("some");
        assert_eq!(detail.document_number, "RCP-1");
        assert_eq!(detail.amount_minor, 10701);
        assert_eq!(detail.customer_name, "Acme Co");
        assert_eq!(detail.journal_id, "journal-9");
        assert_eq!(detail.allocations[0].invoice_number, "INV-1");
        assert_eq!(detail.status, "issued");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/sales/receipts/receipt-1"));
    }

    #[test]
    fn sales_commands_post_exact_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"completionEvidence":{"confirmedAt":1,"confirmedBy":"user-1","invoiceRevision":1,"note":"Delivered"},"id":"inv-9","number":"INV-9","outstanding":"107.01","status":"draft","total":"107.01","version":1},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = sales_invoice_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created = run(port.create_sales_invoice(&sales_create_input(), &key)).expect("created");
        assert_eq!(created.number, "INV-9");
        assert_eq!(created.total, "107.01");
        {
            let calls = seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/sales/invoices"));
            assert_eq!(calls[0].2, key);
        }
        let issue_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"receipt-9"},"context":{}}"#.to_owned(),
                seen: issue_seen.clone(),
            },
        );
        let issue_key = sales_receipt_issue_key("0123456789abcdef0123456789abcdef").expect("key");
        let issued = run(port.issue_sales_receipt("pay-1", &issue_key)).expect("issued");
        assert_eq!(issued.id, "receipt-9");
        let calls = issue_seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/sales/receipts/pay-1/issue"));
        assert_eq!(calls[0].1, "{}");
        assert_eq!(calls[0].2, issue_key);
    }

    #[test]
    fn billing_revision_and_correction_bodies_are_exact() {
        let billing = BusinessBillingFields {
            month: Some("2026-09".to_owned()),
            invoice_date: "2026-09-16".to_owned(),
            due_date: "2026-09-30".to_owned(),
            usage_units: 0,
            usage_evidence: String::new(),
        };
        let revision = BusinessBillRevisionInput {
            expected_version: 1,
            invoice_expected_version: Some(1),
            billing: billing.clone(),
            pricing: Some(ContractPricing {
                kind: "flat".to_owned(),
                amount: Some("90.00".to_owned()),
                tiers: Vec::new(),
            }),
            obligations: None,
            reason: "Correct the usage reading".to_owned(),
        };
        assert_eq!(
            business_bill_revision_body(&revision).expect("body"),
            r#"{"billing":{"dueDate":"2026-09-30","invoiceDate":"2026-09-16","month":"2026-09","usageEvidence":"","usageUnits":0},"expectedVersion":1,"invoiceExpectedVersion":1,"pricing":{"amount":"90.00","kind":"flat"},"reason":"Correct the usage reading"}"#
        );
        let correction = BusinessBillCorrectionInput {
            expected_version: 1,
            invoice_expected_version: 2,
            billing,
            pricing: None,
            obligations: None,
            reason: "Credit the wrong invoice".to_owned(),
            number: "CN-1".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-09-20".to_owned(),
        };
        let body = business_bill_correction_body(&correction).expect("body");
        assert!(body.contains(r#""number":"CN-1""#), "{body}");
        assert!(body.contains(r#""periodId":"period-1""#), "{body}");
        assert!(body.contains(r#""invoiceExpectedVersion":2"#), "{body}");
        let mut bad = correction.clone();
        bad.number = String::new();
        assert!(business_bill_correction_body(&bad).is_err());
        assert_eq!(
            billing_correction_decision_body(1, "  Reviewed against the source  ").expect("body"),
            r#"{"expectedVersion":1,"reason":"Reviewed against the source"}"#
        );
        assert!(billing_correction_decision_body(1, "short").is_err());
        for key in [
            business_bill_revision_key("0123456789abcdef0123456789abcdef"),
            business_bill_correction_key("0123456789abcdef0123456789abcdef"),
            billing_correction_decision_key("post", "0123456789abcdef0123456789abcdef"),
            billing_correction_decision_key("reject", "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(billing_correction_decision_key("approve", "0123456789abcdef0123456789abcdef"), None);
    }

    #[test]
    fn billing_revision_posts_and_correction_decide_shapes() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"bill-9","invoiceId":"inv-9","result":{"allocations":[],"billingKey":"2026-09","items":[],"serviceFrom":"2026-09-16","serviceTo":"2026-09-30","subtotal":"90.00","tax":"6.30","total":"96.30"},"sourceHash":"bhash-9","status":"draft"},"context":{}}"#.to_owned(),
                seen: seen.clone(),
            },
        );
        let key = business_bill_revision_key("0123456789abcdef0123456789abcdef").expect("key");
        let revision = BusinessBillRevisionInput {
            expected_version: 1,
            invoice_expected_version: Some(1),
            billing: BusinessBillingFields {
                month: Some("2026-09".to_owned()),
                invoice_date: "2026-09-16".to_owned(),
                due_date: "2026-09-30".to_owned(),
                usage_units: 0,
                usage_evidence: String::new(),
            },
            pricing: None,
            obligations: None,
            reason: "Correct the usage reading".to_owned(),
        };
        let prepared = run(port.prepare_business_bill_revision("bill-1", &revision, &key)).expect("revision");
        assert_eq!(prepared.id, "bill-9");
        assert_eq!(prepared.total, "96.30");
        {
            let calls = seen.lock().expect("lock");
            assert!(calls[0].0.ends_with("/finance/business-bills/bill-1/revisions"));
            assert_eq!(calls[0].2, key);
        }
        let decide_seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"creditedMinor":10701,"creditJournalId":"journal-9","id":"corr-1","refundId":null,"refundMinor":0,"replacementBillId":"bill-9","status":"posted","version":2},"context":{}}"#.to_owned(),
                seen: decide_seen.clone(),
            },
        );
        let decide_key = billing_correction_decision_key("post", "0123456789abcdef0123456789abcdef").expect("key");
        let decided = run(port.decide_business_bill_correction("corr-1", "post", 1, "Reviewed against the source", &decide_key)).expect("decided");
        assert_eq!(decided.status, "posted");
        assert_eq!(decided.credited_minor, Some(10701));
        assert_eq!(decided.replacement_bill_id.as_deref(), Some("bill-9"));
        let calls = decide_seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/billing-corrections/corr-1/post"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Reviewed against the source"}"#);
        assert_eq!(calls[0].2, decide_key);
    }

    #[test]
    fn fixed_asset_detail_not_found_code_is_none_and_generic_404_errors() {
        let (port, _seen) = get_port(vec![err_reply(404, "ASSET_NOT_FOUND", "Asset not found.")]);
        assert_eq!(run(port.get_fixed_asset_detail("asset-1")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert_eq!(
            run(port.get_fixed_asset_detail("asset-1")).expect_err("generic"),
            FinanceError::NotFound
        );
        let (port, seen) = get_port(vec![]);
        let err = run(port.get_fixed_asset_detail("  ")).expect_err("empty");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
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
    fn held_stamp_appears_only_after_hold_and_clears_on_release() {
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
                ("x-erpx-context-module".to_owned(), "stale".to_owned()),
                ("x-erpx-context-proof".to_owned(), "stale".to_owned()),
            ],
            FakeH {
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        for name in CTX_HEADERS {
            assert_eq!(head_count(&port.send_headers(), name), 0, "{name}");
        }
        port.set_context(Some(
            erpx_client::Context::new(
                "co-a",
                "asg-a",
                7,
                3,
                Some("bkk".to_owned()),
                Some("fin".to_owned()),
            )
            .expect("context")
            .with_module("finance")
            .with_destination("finance")
            .with_proof("proof-1"),
        ));
        let sent = port.send_headers();
        for name in CTX_HEADERS {
            assert_eq!(head_count(&sent, name), 1, "{name}");
        }
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head(&sent, "x-erpx-context-assignment"), Some("asg-a"));
        assert_eq!(head(&sent, "x-erpx-context-revision"), Some("7"));
        assert_eq!(
            head(&sent, "x-erpx-context-assignment-version"),
            Some("3")
        );
        assert_eq!(head(&sent, "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(head(&sent, "x-erpx-workspace-department"), Some("fin"));
        assert_eq!(head(&sent, "x-erpx-context-module"), Some("finance"));
        assert_eq!(head(&sent, "x-erpx-context-destination"), Some("finance"));
        assert_eq!(head(&sent, "x-erpx-context-proof"), Some("proof-1"));
        port.set_context(None);
        for name in CTX_HEADERS {
            assert_eq!(head_count(&port.send_headers(), name), 0, "{name}");
        }
    }

    #[test]
    fn http_context_user_stamp_reaches_void_and_headers_once() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            FakeH {
                seen: seen.clone(),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
                .with_module("finance")
                .with_destination("finance")
                .with_proof("proof-1"),
        )
        .with_context_user("u-1");
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void");
        let sent = seen.lock().expect("lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(head_count(&sent[0], "x-erpx-context-user"), 1);
        assert_eq!(head(&sent[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head(&sent[0], "x-erpx-context-module"), Some("finance"));
        assert_eq!(head(&sent[0], "x-erpx-context-proof"), Some("proof-1"));
        drop(sent);
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            FakeH {
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, None, None).expect("context"),
        )
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            FakeH {
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, None, None).expect("context"),
        )
        .with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head(&sent, "x-erpx-context-user"), None);
    }

    #[test]
    fn send_headers_strip_stale_record_on_get_and_post() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("Authorization".to_owned(), "Bearer kept".to_owned()),
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-1".to_owned(),
                ),
                ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
                (
                    "X-ErPx-CoNtExT-ReCoRd".to_owned(),
                    "stale-3".to_owned(),
                ),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            FakeH {
                seen: seen.clone(),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, Some("bkk".to_owned()), None)
                .expect("context"),
        )
        .with_context_user("u-1");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&sent, "x-erpx-context-company"), 1);
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(head(&sent, "Authorization"), Some("Bearer kept"));
        assert_eq!(head(&sent, "accept"), Some("application/json"));
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void");
        port.post(
            "/invoices/inv1/void",
            "{}",
            &[
                (
                    "X-ERPX-CONTEXT-RECORD".to_owned(),
                    "stale-extra".to_owned(),
                ),
                (
                    "content-type".to_owned(),
                    "application/json".to_owned(),
                ),
            ],
        )
        .expect("post extra");
        port.set_context(None);
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(head_count(&sent, "x-erpx-context-company"), 0);
        let sent = seen.lock().expect("lock");
        assert_eq!(sent.len(), 2);
        for headers in sent.iter() {
            assert_eq!(head_count(headers, "x-erpx-context-record"), 0);
            assert_eq!(head_count(headers, "x-erpx-context-company"), 1);
            assert_eq!(head(headers, "x-erpx-context-company"), Some("co-a"));
            assert_eq!(head_count(headers, "x-erpx-context-user"), 1);
            assert_eq!(head(headers, "x-erpx-context-user"), Some("u-1"));
        }
        assert_eq!(head(&sent[1], "content-type"), Some("application/json"));
    }

    #[test]
    fn context_loss_withholds_user_from_transport_and_restore_restamps_it() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            FakeH {
                seen: seen.clone(),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, Some("bkk".to_owned()), None)
                .expect("context")
                .with_proof("proof-1"),
        )
        .with_context_user("u-1");
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void held");
        port.set_context(None);
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void lost");
        port.set_context(Some(
            erpx_client::Context::new("co-b", "asg-b", 8, 1, None, None).expect("context b"),
        ));
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void restored");
        let sent = seen.lock().expect("lock");
        assert_eq!(sent.len(), 3);
        assert_eq!(head_count(&sent[0], "x-erpx-context-user"), 1);
        assert_eq!(head(&sent[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head_count(&sent[1], "x-erpx-context-user"), 0);
        for name in CTX_HEADERS {
            assert_eq!(head_count(&sent[1], name), 0, "{name}");
        }
        assert_eq!(head(&sent[1], "host"), Some("acme.jesadakorn.com"));
        assert_eq!(head_count(&sent[2], "x-erpx-context-user"), 1);
        assert_eq!(head(&sent[2], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent[2], "x-erpx-context-company"), Some("co-b"));
        assert_eq!(head(&sent[2], "x-erpx-context-proof"), None);
        drop(sent);
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            FakeH {
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        )
        .with_context(
            erpx_client::Context::new("co-a", "asg-a", 7, 3, None, None).expect("context"),
        )
        .with_context_user("u-1")
        .with_context_user("");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 0);
    }

    #[test]
    fn invalid_context_user_replacement_never_retransmits_prior_actor() {
        fn build(
            seen: std::sync::Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>,
        ) -> HttpFinancePort<FakeH> {
            HttpFinancePort::new(
                "http://bank.test",
                "acme",
                vec![
                    ("Authorization".to_owned(), "Bearer kept".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                FakeH { seen },
            )
            .with_context(
                erpx_client::Context::new("co-a", "asg-a", 7, 3, None, None).expect("context"),
            )
            .with_context_user("u-1")
        }
        let mut rejected: Vec<String> = ["", "bad\nuser", "bad\tuser", "bäd"]
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        rejected.push("a".repeat(257));
        for replacement in rejected {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = build(seen.clone()).with_context_user(replacement.as_str());
            let sent = port.send_headers();
            assert_eq!(
                head_count(&sent, "x-erpx-context-user"),
                0,
                "{replacement:?}"
            );
            assert_eq!(head(&sent, "x-erpx-context-user"), None, "{replacement:?}");
            assert_eq!(head(&sent, "Authorization"), Some("Bearer kept"));
            assert_eq!(head(&sent, "x-erpx-context-company"), Some("co-a"));
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void");
            let sent = seen.lock().expect("lock");
            assert_eq!(sent.len(), 1);
            assert_eq!(
                head_count(&sent[0], "x-erpx-context-user"),
                0,
                "{replacement:?}"
            );
            assert_eq!(head(&sent[0], "x-erpx-context-user"), None, "{replacement:?}");
            assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-a"));
            drop(sent);
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = build(seen.clone())
            .with_context_user("")
            .with_context_user("u-2");
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-2"));
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void restamped");
        let sent = seen.lock().expect("lock");
        assert_eq!(head(&sent[0], "x-erpx-context-user"), Some("u-2"));
        drop(sent);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = build(seen.clone());
        port.set_context(Some(
            erpx_client::Context::new("co-b", "asg-b", 8, 1, None, None).expect("context b"),
        ));
        let sent = port.send_headers();
        assert_eq!(head_count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(head(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent, "x-erpx-context-company"), Some("co-b"));
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void preserved");
        let sent = seen.lock().expect("lock");
        assert_eq!(head(&sent[0], "x-erpx-context-user"), Some("u-1"));
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-b"));
    }

    #[test]
    fn refreshed_held_context_reaches_the_transport() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            FakeH {
                seen: seen.clone(),
            },
        );
        let slot = port.shared_context();
        *slot.lock().expect("lock") = Some(
            erpx_client::Context::new("co-a", "asg-a", 9, 2, Some("hq".to_owned()), None)
                .expect("context"),
        );
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void");
        let sent = seen.lock().expect("lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head(&sent[0], "x-erpx-context-assignment"), Some("asg-a"));
        assert_eq!(head(&sent[0], "x-erpx-context-revision"), Some("9"));
        assert_eq!(
            head(&sent[0], "x-erpx-context-assignment-version"),
            Some("2")
        );
        assert_eq!(head(&sent[0], "x-erpx-workspace-branch"), Some("hq"));
    }

    #[test]
    fn shared_context_slot_is_the_single_stamp_source() {
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(
            erpx_client::Context::new("co-a", "asg-a", 9, 2, Some("hq".to_owned()), None)
                .expect("context a"),
        )));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            FakeH {
                seen: seen.clone(),
            },
        )
        .with_shared_context(slot.clone());
        assert!(std::sync::Arc::ptr_eq(&port.shared_context(), &slot));

        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void a");
        *slot.lock().expect("lock") = Some(
            erpx_client::Context::new("co-b", "asg-b", 4, 1, None, None).expect("context b"),
        );
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void b");
        *slot.lock().expect("lock") = None;
        run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("void none");

        let sent = seen.lock().expect("lock");
        assert_eq!(sent.len(), 3);
        assert_eq!(head(&sent[0], "x-erpx-context-company"), Some("co-a"));
        assert_eq!(head(&sent[1], "x-erpx-context-company"), Some("co-b"));
        assert_eq!(head(&sent[1], "x-erpx-context-assignment"), Some("asg-b"));
        assert_eq!(head(&sent[2], "x-erpx-context-company"), None);
    }

    struct Switch {
        slot: std::sync::Arc<std::sync::Mutex<Option<Context>>>,
        next: Option<Context>,
        status: u16,
        body: String,
        fail: bool,
    }

    impl Transport for Switch {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.slot.lock().expect("lock") = self.next.clone();
            if self.fail {
                return Err("network down".into());
            }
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
            *self.slot.lock().expect("lock") = self.next.clone();
            if self.fail {
                return Err("network down".into());
            }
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

    #[test]
    fn scope_switch_during_request_discards_old_reply_and_error_details() {
        fn held(company: &str, assignment: &str) -> Context {
            Context::new(company, assignment, 1, 1, Some("bkk".to_owned()), None)
                .expect("context")
        }
        fn make(
            status: u16,
            body: &str,
            next: Option<Context>,
            fail: bool,
        ) -> HttpFinancePort<Switch> {
            let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(held("co-a", "asg-a"))));
            HttpFinancePort::new(
                "http://bank.test",
                "acme",
                Vec::new(),
                Switch {
                    slot: slot.clone(),
                    next,
                    status,
                    body: body.to_owned(),
                    fail,
                },
            )
            .with_shared_context(slot)
            .with_context_user("u-1")
        }
        let stale = FinanceError::Unavailable(STALE_SCOPE.into());
        let page = r#"{"data":{"items":[],"nextCursor":null},"context":{"role":"accountant","permissions":["finance.read","finance.write"]}}"#;
        let port = make(200, page, Some(held("co-b", "asg-b")), false);
        assert_eq!(run(port.list_invoices(None)).expect_err("stale get"), stale);
        assert_eq!(run(port.access()).expect("access"), Access::none());
        let voided_body = r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#;
        let port = make(200, voided_body, Some(held("co-b", "asg-b")), false);
        assert_eq!(
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect_err("stale post"),
            stale
        );
        let denied = r#"{"error":{"code":"FORBIDDEN","message":"old-scope invoice detail"},"context":{}}"#;
        let port = make(403, denied, None, false);
        assert_eq!(
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3)))
                .expect_err("stale denied"),
            stale
        );
        let port = make(200, voided_body, None, true);
        assert_eq!(
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect_err("stale fail"),
            stale
        );
        let port = make(200, voided_body, Some(held("co-a", "asg-a")), false);
        assert_eq!(
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect("live void").version,
            4
        );
        let port = make(200, page, Some(held("co-a", "asg-a")), false);
        assert!(run(port.list_invoices(None)).expect("live page").items.is_empty());
        assert!(run(port.access()).expect("access").read);
        let port = make(200, voided_body, Some(held("co-a", "asg-a")), true);
        assert_eq!(
            run(port.void_invoice("inv1", 3, &command_key("inv1", 3))).expect_err("live fail"),
            FinanceError::Unavailable("network down".into())
        );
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
        let key = "test-create-key-1";
        let body = format!(r#"{{"data":{{"id":"journal-{key}","number":"J-{key}","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"}},"context":{{}}}}"#);
        let created = created_of(&data(&body), key).expect("created");
        assert_eq!(created.number, format!("J-{key}"));
        assert_eq!(created.debit_minor, 10_000);
        let split = format!(r#"{{"data":{{"id":"journal-{key}","number":"J-{key}","status":"draft","version":1,"debit":"100.00","credit":"99.99","baseCurrency":"THB"}},"context":{{}}}}"#);
        assert!(created_of(&data(&split), key).is_err());
        let stale = format!(r#"{{"data":{{"id":"journal-{key}","number":"J-{key}","status":"draft","version":0,"debit":"100.00","credit":"100.00","baseCurrency":"THB"}},"context":{{}}}}"#);
        assert!(created_of(&data(&stale), key).is_err());
        let foreign = r#"{"data":{"id":"journal-other","number":"J-other","status":"draft","version":1,"debit":"100.00","credit":"100.00","baseCurrency":"THB"},"context":{}}"#;
        assert!(created_of(&data(foreign), key).is_err());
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
        let key = create_key("0123456789abcdef0123456789abcdef").expect("key");
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: format!(r#"{{"data":{{"id":"journal-{key}","number":"J-{key}","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"}},"context":{{}}}}"#),
                seen: seen.clone(),
            },
        );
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
    fn create_rejects_foreign_receipt() {
        let key = create_key("0123456789abcdef0123456789abcdef").expect("key");
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"journal-other","number":"J-other","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"},"context":{}}"#
                    .to_owned(),
                seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            },
        );
        let error = run(port.create_journal(&draft_input(), "THB", &key)).expect_err("foreign");
        assert!(matches!(error, FinanceError::Unavailable(_)), "{error}");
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

    #[test]
    fn account_list_rejects_accounts_for_another_chart() {
        let other = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":{"chart":{"id":"c2"},"accounts":[{"id":"a1","code":"1000","name":"Cash","status":"active","currency":null}],"periods":[]},"context":{}}"#
                    .to_owned(),
            },
        );
        assert!(matches!(
            run(other.list_accounts("c1")),
            Err(FinanceError::Unavailable(_))
        ));
        let missing = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            GetFake {
                status: 200,
                body: r#"{"data":{"accounts":[{"id":"a1","code":"1000","name":"Cash","status":"active","currency":null}],"periods":[]},"context":{}}"#
                    .to_owned(),
            },
        );
        assert!(matches!(
            run(missing.list_accounts("c1")),
            Err(FinanceError::Unavailable(_))
        ));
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
    fn post_closed_period_surfaces_as_conflict_with_server_message() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"PERIOD_CLOSED","message":"The accounting period does not accept postings."},"context":{}}"#
                    .to_owned(),
                seen,
            },
        );
        let error =
            run(port.post_journal("j1", 3, &post_command_key("j1", 3))).expect_err("closed");
        assert_eq!(
            error,
            FinanceError::Conflict("The accounting period does not accept postings.".to_owned())
        );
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

    fn supplier_batch_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "company_id": "company-1",
            "currency": "THB",
            "bank_account_id": "bank-1",
            "planned_date": "2026-10-08",
            "status": "draft",
            "version": 1,
            "pending_count": 2,
            "failed_count": 0,
            "unknown_count": 1,
            "created_by": "preparer-1",
            "approved_by": null,
            "approval_reason": null,
            "exported_by": null,
            "export_command_id": null,
            "export_hash": null,
            "created_at": 1700000000,
            "updated_at": 1700000001
        })
    }

    #[test]
    fn supplier_batch_list_reads_rows_abilities_and_exact_path() {
        let body = serde_json::json!({
            "data": [supplier_batch_row("batch-1"), supplier_batch_row("batch-2")],
            "context": {"userId": "user-1", "canRead": true, "canCreate": true, "canApprove": false, "canPay": true}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let port = port.with_context(
            erpx_client::Context::new("company-1", "asg-1", 1, 1, None, None).expect("context"),
        );
        let page = run(port.list_supplier_batches()).expect("supplier batch page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].company_id, "company-1");
        assert_eq!(page.items[0].planned_date, "2026-10-08");
        assert_eq!(page.items[0].pending_count, 2);
        assert_eq!(page.items[0].unknown_count, 1);
        assert!(page.access.read && page.access.can_write() && page.access.can_pay());
        assert!(!page.access.can_approve());
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/supplier-batches"), "{}", calls[0]);
        assert!(!calls[0].contains('?'));
    }

    #[test]
    fn supplier_batch_list_rejects_foreign_duplicate_and_oversized_rows() {
        let mut foreign = supplier_batch_row("batch-1");
        foreign["company_id"] = serde_json::json!("company-2");
        assert!(supplier_batches_of(std::slice::from_ref(&foreign), Some("company-1")).is_err());
        let duplicates = vec![supplier_batch_row("batch-1"), supplier_batch_row("batch-1")];
        assert!(supplier_batches_of(&duplicates, Some("company-1")).is_err());
        let oversized: Vec<Value> = (0..201)
            .map(|index| supplier_batch_row(&format!("batch-{index}")))
            .collect();
        assert!(supplier_batches_of(&oversized, Some("company-1")).is_err());
        let mut bad_status = supplier_batch_row("batch-1");
        bad_status["status"] = serde_json::json!("paid");
        assert!(supplier_batch_of(&bad_status).is_none());
        let mut bad_date = supplier_batch_row("batch-1");
        bad_date["planned_date"] = serde_json::json!("08/10/2026");
        assert!(supplier_batch_of(&bad_date).is_none());
        let mut bad_count = supplier_batch_row("batch-1");
        bad_count["failed_count"] = serde_json::json!(-1);
        assert!(supplier_batch_of(&bad_count).is_none());
        let mut missing_counts = supplier_batch_row("batch-1");
        missing_counts
            .as_object_mut()
            .expect("object")
            .remove("pending_count");
        let parsed = supplier_batch_of(&missing_counts).expect("counts default");
        assert_eq!(parsed.pending_count, 0);
    }

    #[test]
    fn supplier_batch_list_default_is_unavailable_not_fabricated() {
        assert!(matches!(
            run(SummaryOnly.list_supplier_batches()).expect_err("default"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn expense_access_default_is_none_not_granted() {
        assert_eq!(
            run(SummaryOnly.expense_access()).expect("default"),
            Access::none()
        );
    }

    #[test]
    fn expense_access_reads_expense_permissions_from_expenses() {
        let body = r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","role":"accountant","permissions":["expense.read","expense.prepare"]}}"#;
        let (port, seen) = get_port(vec![reply(body)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        let access = run(port.expense_access()).expect("access");
        assert!(access.read && access.can_write());
        assert!(!access.can_approve() && !access.pay);
        assert_eq!(access.role.as_deref(), Some("accountant"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/holdings/acme/expenses"), "{}", calls[0]);
        assert!(!calls[0].contains("/finance/"), "{}", calls[0]);
        assert!(!calls[0].contains('?'));
        drop(calls);
        let invoice_perms = r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","role":"accountant","permissions":["finance.read","finance.write","finance.approve","finance.pay"]}}"#;
        let (port, _seen) = get_port(vec![reply(invoice_perms)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert_eq!(
            run(port.expense_access()).expect("invoice permissions ignored"),
            Access {
                role: Some("accountant".to_owned()),
                ..Access::none()
            }
        );
        let manager = r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","role":"accountant","permissions":["people.manage"]}}"#;
        let (port, _seen) = get_port(vec![reply(manager)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        let access = run(port.expense_access()).expect("people manager");
        assert!(access.read && access.can_write());
    }

    #[test]
    fn expense_access_ignores_untrusted_grant_fields() {
        let body = r#"{"data":{"canWrite":true,"access":{"write":true}},"context":{"companyId":"co-a","role":"admin","canCreate":true,"canRead":true,"permissions":["finance.write"]}}"#;
        let (port, _seen) = get_port(vec![reply(body)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert_eq!(
            run(port.expense_access()).expect("empty permissions"),
            Access {
                role: Some("admin".to_owned()),
                ..Access::none()
            }
        );
        let bare = r#"{"data":[{"id":"chart-1","name":"Main","base_currency":"THB","status":"active"}],"context":{"canCreate":true}}"#;
        let (port, _seen) = get_port(vec![reply(bare)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert!(matches!(
            run(port.expense_access()).expect_err("no permissions"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn expense_access_rejects_stale_tenant_reply() {
        let body = r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-b","permissions":["expense.read","expense.prepare"]}}"#;
        let (port, _seen) = get_port(vec![reply(body)]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert_eq!(
            run(port.expense_access()).expect_err("stale tenant"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
    }

    #[test]
    fn expense_access_requires_sealed_company_context() {
        let authorized = |port: HttpFinancePort<QueueFake>| {
            port.with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1")
        };
        let sealed = r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","role":"finance_preparer","permissions":["expense.read","expense.prepare","expense.approve","expense.pay"]}}"#;
        let (port, _seen) = get_port(vec![reply(sealed)]);
        let access = run(authorized(port).expense_access()).expect("sealed access");
        assert!(access.read && access.can_write() && access.can_approve() && access.can_pay());
        assert_eq!(access.role.as_deref(), Some("finance_preparer"));
        for body in [
            r#"{"data":{"expenses":[],"options":{}},"context":{"role":"finance_preparer","permissions":["expense.prepare"]}}"#,
            r#"{"data":{"expenses":[],"options":{}},"context":{"company_id":"co-a","role":"finance_preparer","permissions":["expense.prepare"]}}"#,
            r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","permissions":["expense.prepare"]}}"#,
            r#"{"data":{"expenses":[],"options":{}},"context":{"companyId":"co-a","role":"","permissions":["expense.prepare"]}}"#,
        ] {
            let (port, _seen) = get_port(vec![reply(body)]);
            assert!(
                matches!(
                    run(authorized(port).expense_access()).expect_err("unbound grants"),
                    FinanceError::Unavailable(_)
                ),
                "{body}"
            );
        }
        let (port, seen) = get_port(vec![reply(sealed)]);
        assert_eq!(
            run(port.expense_access()).expect_err("no held context"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        assert!(seen.lock().expect("lock").is_empty());
        let (port, seen) = get_port(vec![reply(sealed)]);
        let port = port.with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context"),
        );
        assert_eq!(
            run(port.expense_access()).expect_err("no context user"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        assert!(seen.lock().expect("lock").is_empty());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"expense-1","status":"draft","stage":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        assert_eq!(
            run(port.create_expense(&expense_create_input(), "expense-create-0123456789abcdef"))
                .expect_err("no held context"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn expense_access_denied_and_unauthorized_surface() {
        let (port, _seen) = get_port(vec![err_reply(403, "FORBIDDEN", "No access.")]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert_eq!(
            run(port.expense_access()).expect_err("denied"),
            FinanceError::Forbidden("No access.".to_owned())
        );
        let (port, _seen) = get_port(vec![err_reply(401, "UNAUTHORIZED", "Sign in.")]);
        let port = port
            .with_context(
                Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None)
                    .expect("context"),
            )
            .with_context_user("u-1");
        assert_eq!(
            run(port.expense_access()).expect_err("unauthenticated"),
            FinanceError::Unauthorized
        );
    }

    #[test]
    fn supplier_batch_access_defaults_read_false_without_evidence() {
        let absent = serde_json::json!({
            "data": [],
            "context": {"canCreate": true, "canApprove": false, "canPay": true}
        })
        .to_string();
        let access = supplier_batch_access_of_body(&absent);
        assert!(!access.read && access.can_write() && access.can_pay());
        assert!(!access.can_approve());
        let denied = serde_json::json!({
            "data": [],
            "context": {"canRead": false, "canCreate": true, "canPay": true}
        })
        .to_string();
        assert!(!supplier_batch_access_of_body(&denied).read);
        let malformed_flag = serde_json::json!({
            "data": [],
            "context": {"canRead": "yes", "canCreate": true}
        })
        .to_string();
        assert!(!supplier_batch_access_of_body(&malformed_flag).read);
        let allowed = serde_json::json!({
            "data": [],
            "context": {"canRead": true, "canCreate": true, "canPay": true}
        })
        .to_string();
        let access = supplier_batch_access_of_body(&allowed);
        assert!(access.read && access.can_write() && access.can_pay());
        let permitted = serde_json::json!({
            "data": [],
            "context": {"permissions": ["finance.read", "finance.write", "finance.pay"]}
        })
        .to_string();
        let access = supplier_batch_access_of_body(&permitted);
        assert!(access.read && access.can_write() && access.can_pay());
        assert_eq!(supplier_batch_access_of_body("{}"), Access::none());
        assert_eq!(supplier_batch_access_of_body("not json"), Access::none());
        let body = serde_json::json!({
            "data": [supplier_batch_row("batch-1")],
            "context": {"userId": "user-1", "canCreate": true, "canApprove": false, "canPay": true}
        })
        .to_string();
        let (port, _seen) = get_port(vec![reply(&body)]);
        let port = port.with_context(
            erpx_client::Context::new("company-1", "asg-1", 1, 1, None, None).expect("context"),
        );
        let page = run(port.list_supplier_batches()).expect("supplier batch page");
        assert!(!page.access.read && page.access.can_write() && page.access.can_pay());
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
        let error = run(SummaryOnly.get_accrual_schedule_detail("sched-1"))
            .expect_err("default schedule detail must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
        let error = run(SummaryOnly.get_accrual_run_detail("run-1"))
            .expect_err("default run detail must fail");
        assert!(matches!(error, FinanceError::Unavailable(_)));
    }

    #[test]
    fn accrual_schedule_detail_found_missing_denied_and_duplicate() {
        let (port, seen) = get_port(vec![reply(&accrual_workspace_body())]);
        let outcome = run(port.get_accrual_schedule_detail("  sched-1  ")).expect("found");
        let AccrualScheduleDetailOutcome::Found(detail) = outcome else {
            panic!("expected found schedule detail");
        };
        assert_eq!(detail.schedule.id, "sched-1");
        assert_eq!(detail.runs.len(), 1);
        assert_eq!(detail.runs[0].id, "run-1");
        assert!(detail.access.read && detail.access.write);
        assert_eq!(detail.current_user_id.as_deref(), Some("user-9"));
        assert!(
            seen.lock()
                .expect("lock")[0]
                .ends_with("/finance/accrual-schedules")
        );
        let (port, _) = get_port(vec![reply(&accrual_workspace_body())]);
        assert_eq!(
            run(port.get_accrual_schedule_detail("sched-404")).expect("missing"),
            AccrualScheduleDetailOutcome::Missing
        );
        let (port, _) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert_eq!(
            run(port.get_accrual_schedule_detail("sched-1")).expect("denied"),
            AccrualScheduleDetailOutcome::Denied
        );
        let mut body: Value =
            serde_json::from_str(&accrual_workspace_body()).expect("workspace json");
        let duplicate = body["data"]["schedules"][0].clone();
        body["data"]["schedules"]
            .as_array_mut()
            .expect("schedules")
            .push(duplicate);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_accrual_schedule_detail("sched-1")).expect("duplicate"),
            AccrualScheduleDetailOutcome::Duplicate
        );
    }

    #[test]
    fn accrual_run_detail_found_missing_denied_and_duplicate() {
        let (port, _) = get_port(vec![reply(&accrual_workspace_body())]);
        let outcome = run(port.get_accrual_run_detail("run-1")).expect("found");
        let AccrualRunDetailOutcome::Found(detail) = outcome else {
            panic!("expected found run detail");
        };
        assert_eq!(detail.run.id, "run-1");
        assert_eq!(detail.run.schedule_id, "sched-1");
        assert_eq!(
            detail.schedule.map(|schedule| schedule.id),
            Some("sched-1".to_owned())
        );
        assert_eq!(detail.current_user_id.as_deref(), Some("user-9"));
        let (port, _) = get_port(vec![reply(&accrual_workspace_body())]);
        assert_eq!(
            run(port.get_accrual_run_detail("run-404")).expect("missing"),
            AccrualRunDetailOutcome::Missing
        );
        let (port, _) = get_port(vec![err_reply(401, "UNAUTHORIZED", "Sign in required.")]);
        assert_eq!(
            run(port.get_accrual_run_detail("run-1")).expect("denied"),
            AccrualRunDetailOutcome::Denied
        );
        let mut body: Value =
            serde_json::from_str(&accrual_workspace_body()).expect("workspace json");
        let duplicate_run = body["data"]["runs"][0].clone();
        body["data"]["runs"]
            .as_array_mut()
            .expect("runs")
            .push(duplicate_run);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_accrual_run_detail("run-1")).expect("duplicate run"),
            AccrualRunDetailOutcome::Duplicate
        );
        let mut body: Value =
            serde_json::from_str(&accrual_workspace_body()).expect("workspace json");
        let duplicate_schedule = body["data"]["schedules"][0].clone();
        body["data"]["schedules"]
            .as_array_mut()
            .expect("schedules")
            .push(duplicate_schedule);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_accrual_run_detail("run-1")).expect("duplicate schedule"),
            AccrualRunDetailOutcome::Duplicate
        );
    }

    #[test]
    fn accrual_detail_rejects_blank_id_before_transport() {
        let (port, seen) = get_port(vec![reply(&accrual_workspace_body())]);
        assert!(matches!(
            run(port.get_accrual_schedule_detail("  ")),
            Err(FinanceError::Invalid(_))
        ));
        assert!(matches!(
            run(port.get_accrual_run_detail("")),
            Err(FinanceError::Invalid(_))
        ));
        assert!(seen.lock().expect("lock").is_empty());
    }

    #[test]
    fn accrual_detail_stale_company_switch_is_not_missing_or_denied() {
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(
            erpx_client::Context::new(
                "co-a",
                "asg-a",
                1,
                1,
                Some("bkk".to_owned()),
                None,
            )
            .expect("context a"),
        )));
        let next = erpx_client::Context::new(
            "co-b",
            "asg-b",
            1,
            1,
            Some("bkk".to_owned()),
            None,
        )
        .expect("context b");
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Switch {
                slot: slot.clone(),
                next: Some(next),
                status: 200,
                body: accrual_workspace_body(),
                fail: false,
            },
        )
        .with_shared_context(slot.clone())
        .with_context_user("u-1");
        assert_eq!(
            run(port.get_accrual_schedule_detail("sched-1")).expect_err("stale schedule"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(
            erpx_client::Context::new(
                "co-a",
                "asg-a",
                1,
                1,
                Some("bkk".to_owned()),
                None,
            )
            .expect("context a"),
        )));
        let next = erpx_client::Context::new(
            "co-b",
            "asg-b",
            1,
            1,
            Some("bkk".to_owned()),
            None,
        )
        .expect("context b");
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Switch {
                slot: slot.clone(),
                next: Some(next),
                status: 200,
                body: accrual_workspace_body(),
                fail: false,
            },
        )
        .with_shared_context(slot)
        .with_context_user("u-1");
        assert_eq!(
            run(port.get_accrual_run_detail("run-1")).expect_err("stale run"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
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
            Some("company-1"),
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
        assert!(
            period_close_workspace_of(&parsed, "period-2", Some("company-1"), Access::none(), None)
                .is_err()
        );
        assert!(
            period_close_workspace_of(&parsed, "period-1", Some("company-2"), Access::none(), None)
                .is_err()
        );
        let mut no_company = parsed.clone();
        no_company["period"]
            .as_object_mut()
            .expect("period object")
            .remove("company_id");
        assert!(
            period_close_workspace_of(&no_company, "period-1", None, Access::none(), None).is_err()
        );
        let mut split = parsed.clone();
        split["blockers"] = Value::from(3);
        assert!(
            period_close_workspace_of(&split, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
        let mut bad_state = parsed.clone();
        bad_state["period"]["state"] = Value::from("archived");
        assert!(
            period_close_workspace_of(&bad_state, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
        let mut negative = parsed.clone();
        negative["readiness"]["draftJournals"] = Value::from(-1);
        assert!(
            period_close_workspace_of(&negative, "period-1", Some("company-1"), Access::none(), None)
                .is_err()
        );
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
    fn period_workspace_rejects_wrong_company_and_stale_switch() {
        fn held(company: &str, assignment: &str) -> Context {
            Context::new(company, assignment, 1, 1, Some("bkk".to_owned()), None)
                .expect("context")
        }
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let matching = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        )
        .with_context(held("company-1", "asg-1"));
        assert_eq!(
            run(matching.get_period_close_workspace("period-1"))
                .expect("matching workspace")
                .period
                .id,
            "period-1"
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            PeriodGetFake {
                status: 200,
                body: period_workspace_body(),
                seen: seen.clone(),
            },
        )
        .with_context(held("company-2", "asg-1"));
        assert!(matches!(
            run(wrong.get_period_close_workspace("period-1")).expect_err("wrong company"),
            FinanceError::Unavailable(_)
        ));
        let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(held("company-1", "asg-a"))));
        let stale = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Switch {
                slot: slot.clone(),
                next: Some(held("company-2", "asg-b")),
                status: 200,
                body: period_workspace_body(),
                fail: false,
            },
        )
        .with_shared_context(slot)
        .with_context_user("u-1");
        assert_eq!(
            run(stale.get_period_close_workspace("period-1")).expect_err("stale workspace"),
            FinanceError::Unavailable(STALE_SCOPE.into())
        );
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
