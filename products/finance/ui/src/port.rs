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
        self.write && self.approve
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
pub enum FinanceError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for FinanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FinanceError::Unauthorized => write!(f, "unauthorized"),
            FinanceError::Forbidden(message) => write!(f, "forbidden: {message}"),
            FinanceError::NotFound => write!(f, "not found"),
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
        period_id: &'a str,
        entry_date: &'a str,
        memo: &'a str,
        key: &'a str,
    ) -> Fut<'a, ReversedJournal> {
        let _ = (id, period_id, entry_date, memo, key);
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
        let _ = (id, expected_version, reason, beneficiary_name, beneficiary_account, key);
        Box::pin(async move {
            Err(FinanceError::Unavailable(
                "refund approval is not available on this connection".into(),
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
            if let Some(found) = access_of_body(&reply.body) {
                if let Ok(mut slot) = self.seen.lock() {
                    *slot = found;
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
        let body = decision_body(expected_version, proof, approve).map_err(FinanceError::Invalid)?;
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
    row.get(key).and_then(Value::as_i64)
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
            Some(amount) if amount >= 0 => Ok(amount),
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
        out.push(JournalLine {
            account_id: req_text(line, "account_id").unwrap_or_default(),
            account_code: req_text(line, "code").unwrap_or_default(),
            account_name: req_text(line, "name").unwrap_or_default(),
            description: req_text(line, "description").unwrap_or_default(),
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
        source_type: req_text(row, "source_type").unwrap_or_default(),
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
        description: req_text(row, "description").unwrap_or_default(),
        transaction_date: req_text(row, "transaction_date")?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency").filter(|value| !value.is_empty())?,
        match_status: req_text(row, "match_status").filter(|value| !value.is_empty())?,
        matched_type: opt_text(row, "matched_type")?,
        matched_id: opt_text(row, "matched_id")?,
        version,
        bank_account: req_text(row, "bank_account").unwrap_or_default(),
        statement_number: req_text(row, "statement_number").unwrap_or_default(),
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
        number: req_text(row, "payment_number").unwrap_or_default(),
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
        invoice_number: req_text(row, "invoice_number").unwrap_or_default(),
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
        data.get(key)
            .and_then(Value::as_bool)
            .ok_or_else(malformed)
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

fn approved_of(data: &Value, id: &str, expected_version: i64) -> Result<ApprovedRefund, FinanceError> {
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
    validate_approve(expected_version, reason, beneficiary_name, beneficiary_account)?;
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

pub fn validate_reverse(period_id: &str, entry_date: &str) -> Result<(), String> {
    let period = period_id.trim();
    if period.is_empty() || period.chars().count() > 128 {
        return Err("Choose an open period for the reversal.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Choose a valid reversal date.".into());
    }
    Ok(())
}

pub fn reverse_body(period_id: &str, entry_date: &str, memo: &str) -> Result<String, String> {
    validate_reverse(period_id, entry_date)?;
    let mut body = serde_json::json!({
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
            if expected_version < 1 {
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
            let body = reverse_body(period_id, entry_date, memo).map_err(FinanceError::Invalid)?;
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
            let body = approve_body(expected_version, reason, beneficiary_name, beneficiary_account)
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
        let padded = access_of_body(
            r#"{"data":{},"context":{"permissions":["finance.read "]}}"#,
        )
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
        let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":10000},{"debit_minor":2345}]},"context":{}}"#;
        let detail = journal_detail_of(&data(body), "j1").expect("detail");
        assert_eq!(detail.journal.total_minor, 12_345);
        assert_eq!(detail.credit_total, 0);
        assert!(!detail.balanced());
        assert_eq!(detail.gap_minor(), 12_345);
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
            self.seen
                .lock()
                .expect("lock")
                .push(headers.to_vec());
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
            vec![(
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            )],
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
        assert_eq!(
            head(&a[0], "x-erpx-context-assignment-version"),
            Some("1")
        );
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
        let absent = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB"},"lines":[{"debit_minor":5}]},"context":{}}"#;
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
        assert!(calls[0]
            .0
            .ends_with("/finance/bank/transactions/bt1/reconcile"));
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
        let body = reverse_body(" period-2 ", "2026-02-01", " Correction posted ").expect("body");
        let sent: Value = serde_json::from_str(&body).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "periodId": "period-2",
                "entryDate": "2026-02-01",
                "memo": "Correction posted"
            })
        );
        let bare = reverse_body("period-2", "2026-02-01", "  ").expect("body");
        let sent: Value = serde_json::from_str(&bare).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({"periodId": "period-2", "entryDate": "2026-02-01"})
        );
        assert!(reverse_body(" ", "2026-02-01", "").is_err());
        assert!(reverse_body("period-2", "2026-02-30", "").is_err());
        assert!(reverse_body("period-2", "01/02/2026", "").is_err());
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
            run(port.reverse_journal("j1", "period-2", "2026-02-01", "Correction posted", &key))
                .expect("reversed");
        assert_eq!(done.reversed_journal_id, "j1");
        assert_eq!(done.reversal_journal_id, format!("reversal-{key}"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/journals/j1/reverse"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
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
        let error = run(port.reverse_journal("j1", "period-2", "2026-02-01", "", &key))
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
        let error = run(port.reverse_journal("j1", "period-2", "2026-13-01", "", &key))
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
        let (port, _seen) =
            get_port(vec![err_reply(404, "REFUND_NOT_FOUND", "Refund obligation not found.")]);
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
        assert_eq!(key, approve_key("0123456789abcdef0123456789abcdef").expect("key"));
        assert_ne!(key, approve_key("fedcba9876543210fedcba9876543210").expect("key"));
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
        let done = run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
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
        let error = run(port.approve_refund("rf1", 0, "Verified return", "Acme Co", "123-456", &key))
            .expect_err("rejected");
        assert!(matches!(error, FinanceError::Invalid(_)));
        let error = run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", "bad"))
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
        let error = run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
            .expect_err("denied");
        assert_eq!(
            error,
            FinanceError::Forbidden("The refund requires independent review.".to_owned())
        );
    }
}
