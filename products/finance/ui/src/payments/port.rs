use erpx_client::wire::{command_key as wire_command_key, escape, text_of};
use erpx_client::{ContextIdentity, Transport};
use serde_json::Value;

use super::{
    Access, BankMatch, BankTransaction, FinanceError, HttpFinancePort, JournalDetail, PeriodRef,
    Refund, STALE_SCOPE, SupplierBatch, SupplierBatchInstruction, MAX_MINOR, access_of_body,
    bank_txn_of, context_user_id, contract_csv_rows, data_of, decision_body, opt_present_text,
    opt_str, opt_text, parse_minor, req_minor, req_text, rows_of, valid_command_key, valid_date,
};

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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaymentListFilters {
    pub q: String,
    pub status: String,
}

impl PaymentListFilters {
    pub fn is_empty(&self) -> bool {
        self.q.is_empty() && self.status.is_empty()
    }
}

pub fn payment_list_filters_ok(filters: &PaymentListFilters) -> bool {
    matches!(
        filters.status.as_str(),
        "" | "draft" | "approved" | "released" | "settled" | "voided"
    ) && filters.q.chars().count() <= 180
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRecordsPage {
    pub items: Vec<Payment>,
    pub next_cursor: Option<String>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentObligation {
    pub id: String,
    pub source_type: String,
    pub source_label: String,
    pub source_id: String,
    pub due_date: Option<String>,
    pub currency: String,
    pub amount_minor: i64,
    pub status: String,
    pub next_action: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentObligationPage {
    pub items: Vec<PaymentObligation>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedPaymentFile {
    pub format: String,
    pub rows: i64,
    pub sha256: String,
    pub content: String,
    pub settlement_required: bool,
}

pub const PAYMENT_RECORDS_PAGE_SIZE: usize = 30;

pub fn payment_record_key(payment: &Payment) -> String {
    format!("{}:{}", payment.payment_date, payment.number)
}

pub fn payment_records_page(
    rows: &[Payment],
    filters: &PaymentListFilters,
    cursor: Option<&str>,
    access: Access,
) -> Result<PaymentRecordsPage, FinanceError> {
    if !payment_list_filters_ok(filters) {
        return Err(FinanceError::Invalid("use the payment list filters".into()));
    }
    let needle = filters.q.trim().to_lowercase();
    let mut filtered: Vec<&Payment> = rows
        .iter()
        .filter(|payment| {
            (needle.is_empty()
                || payment.number.to_lowercase().contains(&needle)
                || payment.counterparty.to_lowercase().contains(&needle))
                && (filters.status.is_empty() || payment.status == filters.status)
        })
        .collect();
    filtered.sort_by(|left, right| payment_record_key(right).cmp(&payment_record_key(left)));
    let start = match cursor.filter(|value| !value.is_empty()) {
        None => 0,
        Some(wanted) => filtered
            .iter()
            .position(|payment| payment_record_key(payment) == wanted)
            .map(|index| index + 1)
            .ok_or_else(|| FinanceError::Invalid("payment page cursor is stale".into()))?,
    };
    let end = (start + PAYMENT_RECORDS_PAGE_SIZE).min(filtered.len());
    let items = filtered[start..end].iter().map(|payment| (*payment).clone()).collect::<Vec<Payment>>();
    let next_cursor = (end < filtered.len()).then(|| payment_record_key(filtered[end - 1]));
    Ok(PaymentRecordsPage {
        items,
        next_cursor,
        access,
    })
}

pub fn payment_next_action(status: &str, source_type: &str) -> String {
    match source_type {
        "generic_payment" => {
            if matches!(status, "draft" | "in_review") {
                "Submit for independent approval"
            } else if status == "approved" {
                "Release through Treasury"
            } else {
                "Match bank evidence"
            }
        }
        "supplier_batch" => {
            if status == "draft" {
                "Review beneficiaries and approve"
            } else if status == "approved" {
                "Export through Treasury"
            } else {
                "Confirm each bank result"
            }
        }
        "refund" => {
            if status == "pending" {
                "Review and approve refund"
            } else {
                "Prepare or confirm refund instruction"
            }
        }
        _ => {
            if status == "draft" {
                "Approve payroll or expense payment"
            } else if status == "approved" {
                "Export payment instruction"
            } else {
                "Confirm each bank result"
            }
        }
    }
    .to_owned()
}

pub fn payment_obligations(
    payments: &[Payment],
    refunds: &[Refund],
    supplier: &[(SupplierBatch, Vec<SupplierBatchInstruction>)],
) -> Result<Vec<PaymentObligation>, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment obligation".into());
    let mut rows: Vec<PaymentObligation> = Vec::new();
    for payment in payments {
        if payment.outstanding_minor <= 0 || matches!(payment.status.as_str(), "settled" | "voided") {
            continue;
        }
        rows.push(PaymentObligation {
            id: payment.id.clone(),
            source_type: "generic_payment".to_owned(),
            source_label: if payment.kind == "receipt" {
                "Customer receipt payment".to_owned()
            } else {
                "Supplier payment".to_owned()
            },
            source_id: payment.number.clone(),
            due_date: Some(payment.payment_date.clone()),
            currency: payment.currency.clone(),
            amount_minor: payment.outstanding_minor,
            status: payment.status.clone(),
            next_action: payment_next_action(&payment.status, "generic_payment"),
            href: format!("finance/payments/{}", payment.id),
        });
    }
    for (batch, instructions) in supplier {
        let pending = instructions
            .iter()
            .any(|item| matches!(item.status.as_str(), "exported" | "unknown" | "failed"));
        if batch.status == "exported" && !pending {
            continue;
        }
        let mut amount_minor: i64 = 0;
        for item in instructions {
            if matches!(item.status.as_str(), "reserved" | "exported" | "unknown" | "failed") {
                amount_minor = amount_minor.checked_add(item.amount_minor).ok_or_else(malformed)?;
            }
        }
        rows.push(PaymentObligation {
            id: batch.id.clone(),
            source_type: "supplier_batch".to_owned(),
            source_label: "Supplier payment batch".to_owned(),
            source_id: batch.id.clone(),
            due_date: Some(batch.planned_date.clone()),
            currency: batch.currency.clone(),
            amount_minor,
            status: batch.status.clone(),
            next_action: payment_next_action(&batch.status, "supplier_batch"),
            href: format!("finance/supplier-batches/{}", batch.id),
        });
    }
    for refund in refunds {
        if refund.outstanding_minor <= 0 || !matches!(refund.status.as_str(), "pending" | "approved") {
            continue;
        }
        rows.push(PaymentObligation {
            id: refund.id.clone(),
            source_type: "refund".to_owned(),
            source_label: if refund.direction == "outgoing" {
                "Customer refund".to_owned()
            } else {
                "Supplier refund".to_owned()
            },
            source_id: if refund.number.is_empty() {
                refund.id.clone()
            } else {
                refund.number.clone()
            },
            due_date: None,
            currency: refund.currency.clone(),
            amount_minor: refund.outstanding_minor,
            status: refund.status.clone(),
            next_action: payment_next_action(&refund.status, "refund"),
            href: format!("finance/refunds/{}", refund.id),
        });
    }
    rows.sort_by(|left, right| {
        format!("{}:{}", left.due_date.as_deref().unwrap_or("9999-99-99"), left.id)
            .cmp(&format!("{}:{}", right.due_date.as_deref().unwrap_or("9999-99-99"), right.id))
    });
    Ok(rows)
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
pub struct PaymentWorkspace {
    pub detail: PaymentDetail,
    pub settlement: Option<PaymentSettlement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentSettlement {
    pub(crate) detail: PaymentDetail,
    pub(crate) invoice_outstanding: i64,
    pub(crate) scope: String,
    pub(crate) invoice: String,
    pub(crate) number: String,
    pub(crate) banks: Vec<BankTransaction>,
    pub(crate) periods: Vec<PeriodRef>,
}

impl PaymentSettlement {
    fn from_workspace(detail: &PaymentDetail, data: &Value, scope: Option<String>) -> Option<Self> {
        let p = &detail.payment;
        let payer = detail.current_user_id.as_deref()?;
        let approver = detail.approved_by.as_deref()?;
        let invoice = detail.settlement_invoice_id.as_deref()?;
        if !detail.access.read
            || !detail.access.can_pay()
            || payer.trim().is_empty()
            || approver.trim().is_empty()
            || detail.created_by.trim().is_empty()
            || payer == approver
            || payer == detail.created_by
            || approver == detail.created_by
            || detail.released_by.as_deref() != Some(payer)
            || detail.bank_account.as_deref()?.trim().is_empty()
            || !p.id.starts_with("pay-")
            || p.status != "released"
            || detail.journal_id.is_some()
            || !detail.allocations.is_empty()
            || detail.withheld_minor != 0
            || p.amount_minor <= 0
            || p.outstanding_minor != p.amount_minor
            || !valid_date(&p.payment_date)
            || !(1..9_007_199_254_740_991).contains(&detail.version)
            || p.amount_minor > MAX_MINOR
            || invoice.trim().is_empty()
            || !data["reversal"].is_null()
        {
            return None;
        }
        let (kind, signed) = match p.kind.as_str() {
            "receipt" => ("receivable", p.amount_minor),
            "payment" => ("payable", -p.amount_minor),
            _ => return None,
        };
        let [row] = data["invoices"].as_array()?.as_slice() else {
            return None;
        };
        if row["id"] != invoice
            || row["kind"] != kind
            || !matches!(row["status"].as_str(), Some("posted" | "partially_paid"))
            || req_minor(row, "outstanding_minor")? < p.amount_minor
            || row["version"].as_i64()? < 1
        {
            return None;
        }
        let mut banks = Vec::new();
        for row in data["bankTransactions"].as_array()? {
            let bank = bank_txn_of(row)?;
            if bank.currency != p.currency
                || bank.amount_minor != signed
                || bank.version > 9_007_199_254_740_991
                || !valid_date(&bank.transaction_date)
                || bank.transaction_date < p.payment_date
                || bank.matched_id.is_some()
                || bank.matched_type.is_some()
                || !matches!(bank.match_status.as_str(), "unmatched" | "proposed")
                || banks.iter().any(|b: &BankTransaction| b.id == bank.id)
            {
                return None;
            }
            banks.push(bank);
        }
        let mut periods = Vec::new();
        for row in data["periods"].as_array()? {
            let id = req_text(row, "id")?;
            let start_date = req_text(row, "start_date")?;
            let end_date = req_text(row, "end_date")?;
            if id.trim().is_empty()
                || !valid_date(&start_date)
                || !valid_date(&end_date)
                || end_date < start_date
                || periods.iter().any(|p: &PeriodRef| p.id == id)
                || row.get("state").is_some_and(|s| s != "open")
            {
                return None;
            }
            periods.push(PeriodRef {
                id,
                name: req_text(row, "name")?,
                start_date,
                end_date,
                state: "open".into(),
            });
        }
        Some(Self {
            detail: detail.clone(),
            scope: scope?,
            invoice: invoice.into(),
            invoice_outstanding: req_minor(row, "outstanding_minor")?,
            number: req_text(row, "invoice_number")?,
            banks,
            periods,
        })
    }

    pub(crate) fn request(
        &self,
        bank: &str,
        period: &str,
        reference: &str,
        proof: &str,
    ) -> Result<(String, String, String), FinanceError> {
        let invalid = || {
            FinanceError::Invalid("Choose matching evidence, an open period covering the bank date, a bank reference and payment proof.".into())
        };
        let evidence = self
            .banks
            .iter()
            .find(|b| b.id == bank)
            .ok_or_else(invalid)?;
        let reference = reference.trim();
        let proof = proof.trim();
        if !(2..=160).contains(&reference.encode_utf16().count())
            || !(3..=1000).contains(&proof.encode_utf16().count())
            || !self.periods.iter().any(|p| {
                p.id == period
                    && p.start_date <= evidence.transaction_date
                    && p.end_date >= evidence.transaction_date
            })
        {
            return Err(invalid());
        }
        let minor = self.detail.payment.outstanding_minor;
        let suffix = format!("/payments/{}/confirm", escape(&self.detail.payment.id));
        let body = serde_json::json!({
            "expectedVersion": self.detail.version, "periodId": period,
            "bankTransactionId": bank, "bankVersion": evidence.version,
            "bankReference": reference, "proof": proof,
            "allocations": [{"invoiceId":self.invoice,"amount":format!("{}.{:02}",minor/100,minor%100)}],
            "attachmentSetIds": []
        }).to_string();
        let key = wire_command_key("finance-payment-confirm", &[&self.scope, &suffix, &body]);
        Ok((suffix, body, key))
    }

    pub(super) fn journal(&self, data: &Value, bank: &str) -> Option<String> {
        if data["id"] != self.detail.payment.id
            || data["status"] != "settled"
            || data["version"] != self.detail.version + 1
            || data["bankTransactionId"] != bank
            || data["withheldMinor"] != 0
            || data["netBankMinor"] != self.detail.payment.outstanding_minor
        {
            return None;
        }
        req_text(data, "journalId").filter(|v| !v.trim().is_empty())
    }

    pub(super) fn verified(&self, found: &PaymentDetail, journal: &str) -> bool {
        found.payment.id == self.detail.payment.id
            && found.version == self.detail.version + 1
            && found.payment.status == "settled"
            && found.payment.outstanding_minor == 0
            && found.access.read
            && found.current_user_id == self.detail.current_user_id
            && found.created_by == self.detail.created_by
            && found.approved_by == self.detail.approved_by
            && found.released_by == self.detail.released_by
            && found.party_id == self.detail.party_id
            && found.bank_account == self.detail.bank_account
            && found.withheld_minor == 0
            && found.payment.amount_minor == self.detail.payment.amount_minor
            && found.payment.currency == self.detail.payment.currency
            && found.payment.kind == self.detail.payment.kind
            && found.journal_id.as_deref() == Some(journal)
            && found.settlement_invoice_id.as_deref() == Some(self.invoice.as_str())
            && matches!(found.allocations.as_slice(), [a] if a.invoice_id == self.invoice && a.amount_minor == self.detail.payment.outstanding_minor)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SettlementReceipt {
    scope: String,
    payment: String,
    payer: String,
    version: i64,
    invoice: String,
    journal: String,
    account: String,
    bank: BankTransaction,
}

impl SettlementReceipt {
    pub(crate) fn applies(&self, detail: &PaymentDetail, scope: &str) -> bool {
        self.scope == scope
            && detail.has_settlement_evidence()
            && detail.payment.id == self.payment
            && detail.current_user_id.as_deref() == Some(self.payer.as_str())
            && detail.released_by == detail.current_user_id
            && detail.version == self.version
            && detail.payment.currency == self.bank.currency
            && detail.bank_account.as_deref() == Some(self.account.as_str())
            && match detail.payment.kind.as_str() {
                "payment" => self.bank.amount_minor == -detail.payment.amount_minor,
                "receipt" => self.bank.amount_minor == detail.payment.amount_minor,
                _ => false,
            }
            && detail.journal_id.as_deref() == Some(self.journal.as_str())
            && detail.settlement_invoice_id.as_deref() == Some(self.invoice.as_str())
    }

    pub(crate) fn bank_id(&self) -> &str {
        &self.bank.id
    }

    pub(crate) fn matches_bank(&self, found: &BankMatch) -> bool {
        let row = &found.selected;
        found.access.read
            && row.id == self.bank.id
            && row.version == self.bank.version + 1
            && row.match_status == "matched"
            && row.matched_type.as_deref() == Some("payment")
            && row.matched_id.as_deref() == Some(self.payment.as_str())
            && row.currency == self.bank.currency
            && row.amount_minor == self.bank.amount_minor
            && row.bank_account == self.account
            && row.statement_number == self.bank.statement_number
            && row.transaction_date == self.bank.transaction_date
            && row.external_id == self.bank.external_id
    }
}

impl PaymentSettlement {
    pub(crate) fn amounts(&self) -> (i64, i64, &str) {
        (
            self.detail.payment.outstanding_minor,
            self.invoice_outstanding - self.detail.payment.outstanding_minor,
            &self.detail.payment.currency,
        )
    }

    pub(crate) fn receipt(&self, bank: &str, journal: &str) -> Option<SettlementReceipt> {
        Some(SettlementReceipt {
            scope: self.scope.clone(),
            payment: self.detail.payment.id.clone(),
            payer: self.detail.current_user_id.clone()?,
            version: self.detail.version.checked_add(1)?,
            invoice: self.invoice.clone(),
            journal: journal.into(),
            account: self.detail.bank_account.clone()?,
            bank: self.banks.iter().find(|b| b.id == bank)?.clone(),
        })
    }
}

impl PaymentDetail {
    pub(crate) fn has_settlement_evidence(&self) -> bool {
        self.access.read
            && self.payment.status == "settled"
            && self.payment.outstanding_minor == 0
            && self.withheld_minor == 0
            && self.payment.amount_minor > 0
            && self
                .journal_id
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty())
            && matches!(self.allocations.as_slice(), [a] if self.settlement_invoice_id.as_deref() == Some(a.invoice_id.as_str()) && a.amount_minor == self.payment.amount_minor)
    }

    pub(crate) fn settlement_journal(&self, found: &JournalDetail) -> bool {
        self.has_settlement_evidence()
            && found.access.read
            && found.journal.state == "posted"
            && self.journal_id.as_deref() == Some(found.journal.id.as_str())
            && found.source_type.as_deref() == Some("payment")
            && found.source_id.as_deref() == Some(self.payment.id.as_str())
            && found.journal.currency == self.payment.currency
            && found.balanced()
            && found.debit_total == self.payment.amount_minor
            && found.journal.total_minor == self.payment.amount_minor
            && found.lines.iter().any(|line| {
                self.bank_account.as_deref() == Some(line.account_id.as_str())
                    && match self.payment.kind.as_str() {
                        "receipt" => {
                            line.debit_minor == self.payment.amount_minor && line.credit_minor == 0
                        }
                        "payment" => {
                            line.credit_minor == self.payment.amount_minor && line.debit_minor == 0
                        }
                        _ => false,
                    }
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedPayment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub bank_evidence_required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocatedPayment {
    pub payment_id: String,
    pub invoice_id: String,
    pub allocated_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedPayment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
    pub fx_reversal_journal_id: Option<String>,
    pub restored_allocations: i64,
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

pub(super) fn payment_context_of(
    body: &str,
    company: Option<&str>,
    user: Option<&str>,
) -> Result<(), FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment workspace".into());
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let context = root
        .get("context")
        .filter(|value| value.is_object())
        .ok_or_else(malformed)?;
    let claimed = text_of(context, "companyId").ok_or_else(malformed)?;
    if company != Some(claimed) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
    }
    if let Some(user) = user {
        if text_of(context, "userId") != Some(user) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
    }
    Ok(())
}

fn payment_detail_of(
    data: &Value,
    id: &str,
    company: Option<&str>,
) -> Result<PaymentDetail, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment workspace".into());
    let raw = data
        .get("payment")
        .filter(|value| !value.is_null())
        .ok_or_else(malformed)?;
    let payment = payment_of(raw).ok_or_else(malformed)?;
    if payment.id != id {
        return Err(malformed());
    }
    let owner = req_text(raw, "company_id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if company != Some(owner.as_str()) {
        return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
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

pub fn validate_payment_allocate(
    invoice_id: &str,
    amount: &str,
    expected_version: i64,
) -> Result<(), String> {
    let invoice_id = invoice_id.trim();
    if invoice_id.is_empty() || invoice_id.encode_utf16().count() > 200 {
        return Err("Choose the open invoice to allocate this payment to.".into());
    }
    if expected_version < 1 {
        return Err("Refresh the payment, then allocate it again.".into());
    }
    if !payment_create_amount_minor(amount).is_some_and(|minor| minor > 0) {
        return Err(
            "Enter an allocation amount greater than zero, with at most two decimal places."
                .into(),
        );
    }
    Ok(())
}

pub fn payment_allocate_body(
    invoice_id: &str,
    amount: &str,
    expected_version: i64,
) -> Result<String, String> {
    validate_payment_allocate(invoice_id, amount, expected_version)?;
    Ok(serde_json::json!({
        "invoiceId": invoice_id.trim(),
        "amount": amount.trim(),
        "expectedVersion": expected_version,
    })
    .to_string())
}

pub fn payment_allocate_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-payment-allocate", &[nonce]))
}

fn allocated_payment_of(
    data: &Value,
    payment_id: &str,
    invoice_id: &str,
) -> Result<AllocatedPayment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment allocation".into());
    let found_payment = req_text(data, "paymentId")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    let found_invoice = req_text(data, "invoiceId")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    if found_payment != payment_id || found_invoice != invoice_id {
        return Err(malformed());
    }
    let allocated_minor = req_text(data, "allocated")
        .and_then(|value| payment_create_amount_minor(&value))
        .filter(|minor| *minor > 0)
        .ok_or_else(malformed)?;
    Ok(AllocatedPayment {
        payment_id: found_payment,
        invoice_id: found_invoice,
        allocated_minor,
    })
}

pub fn validate_payment_reverse(
    period_id: &str,
    entry_date: &str,
    reason: &str,
    expected_version: i64,
) -> Result<(), String> {
    let period_id = period_id.trim();
    if period_id.is_empty() || period_id.encode_utf16().count() > 200 {
        return Err("Choose an open period for the reversal entry date.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the payment, then reverse it again.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Choose a valid reversal entry date.".into());
    }
    if !(3..=500).contains(&reason.trim().chars().count()) {
        return Err(
            "Give a reversal reason of at least three characters, up to 500 characters.".into(),
        );
    }
    Ok(())
}

pub fn payment_reverse_body(
    period_id: &str,
    entry_date: &str,
    reason: &str,
    expected_version: i64,
) -> Result<String, String> {
    validate_payment_reverse(period_id, entry_date, reason, expected_version)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "periodId": period_id.trim(),
        "entryDate": entry_date.trim(),
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn payment_reverse_command_key(
    scope: &str,
    id: &str,
    period_id: &str,
    entry_date: &str,
    reason: &str,
    expected_version: i64,
) -> Option<String> {
    let body = payment_reverse_body(period_id, entry_date, reason, expected_version).ok()?;
    let suffix = format!("/payments/{}/reverse", escape(id.trim()));
    Some(wire_command_key("finance-payment-reverse", &[scope, &suffix, &body]))
}

fn reversed_payment_of(
    data: &Value,
    payment_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<ReversedPayment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed reversed payment".into());
    let id = req_text(data, "id")
        .filter(|value| !value.is_empty())
        .ok_or_else(malformed)?;
    let status = req_text(data, "status").ok_or_else(malformed)?;
    let version = data["version"].as_i64().ok_or_else(malformed)?;
    let reversal_journal_id = req_text(data, "reversalJournalId")
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(malformed)?;
    if id != payment_id
        || status != "voided"
        || version != expected_version.checked_add(1).unwrap_or(i64::MIN)
        || reversal_journal_id != format!("payment-reversal-{key}")
    {
        return Err(malformed());
    }
    let fx_reversal_journal_id = match data.get("fxReversalJournalId") {
        None | Some(Value::Null) => None,
        Some(_) => Some(
            req_text(data, "fxReversalJournalId")
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(malformed)?,
        ),
    };
    if fx_reversal_journal_id
        .as_deref()
        .is_some_and(|value| value != format!("payment-fx-reversal-{key}"))
    {
        return Err(malformed());
    }
    let restored_allocations = data
        .get("restoredAllocations")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 1)
        .ok_or_else(malformed)?;
    Ok(ReversedPayment {
        id,
        status,
        version,
        reversal_journal_id,
        fx_reversal_journal_id,
        restored_allocations,
    })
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

pub(super) fn created_payment_of(data: &Value) -> Result<CreatedPayment, FinanceError> {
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

pub fn validate_payment_export(ids: &[String]) -> Result<(), String> {
    if ids.is_empty() {
        return Err("Select at least one released payment.".into());
    }
    let mut seen: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        let id = id.trim();
        if id.is_empty() || id.encode_utf16().count() > 200 {
            return Err("Select at least one released payment.".into());
        }
        if seen.iter().any(|value| value == id) {
            return Err("Select each released payment once.".into());
        }
        seen.push(id.to_owned());
    }
    Ok(())
}

pub fn payment_export_body(ids: &[String]) -> Result<String, String> {
    validate_payment_export(ids)?;
    Ok(serde_json::json!({
        "paymentIds": ids.iter().map(|id| id.trim()).collect::<Vec<_>>(),
    })
    .to_string())
}

pub fn payment_export_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key("finance-payment-export", &[nonce]))
}

fn payment_export_of(data: &Value, ids: &[String]) -> Result<ExportedPaymentFile, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed payment export".into());
    let exported = ExportedPaymentFile {
        format: req_text(data, "format")
            .filter(|value| value == "csv")
            .ok_or_else(malformed)?,
        rows: req_minor(data, "rows")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        sha256: req_text(data, "sha256")
            .filter(|value| {
                value.len() == 64
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or_else(malformed)?,
        content: req_text(data, "content")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        settlement_required: data
            .get("settlementRequired")
            .and_then(Value::as_bool)
            .ok_or_else(malformed)?,
    };
    if !exported.settlement_required || exported.rows as usize != ids.len() {
        return Err(malformed());
    }
    let encoded =
        serde_json::to_string(&exported.content).map_err(|_| malformed())?;
    if !erpx_client::visit_download::verified(
        encoded.as_bytes(),
        encoded.len(),
        &exported.sha256,
    ) {
        return Err(malformed());
    }
    let rows = contract_csv_rows(&exported.content).map_err(|_| malformed())?;
    let header: std::collections::BTreeSet<&str> = [
        "payment_id",
        "payment_number",
        "payment_date",
        "currency",
        "amount",
        "bank_account",
    ]
    .into_iter()
    .collect();
    if rows.len() != ids.len()
        || rows.iter().any(|row| {
            row.keys().map(String::as_str).collect::<std::collections::BTreeSet<_>>() != header
        })
    {
        return Err(malformed());
    }
    let wanted: std::collections::BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    let found: std::collections::BTreeSet<&str> = rows
        .iter()
        .map(|row| row.get("payment_id").map(String::as_str).unwrap_or_default())
        .collect();
    if found.len() != rows.len() || found != wanted {
        return Err(malformed());
    }
    Ok(exported)
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn payment_page(&self) -> Result<PaymentPage, FinanceError> {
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

    pub(super) fn payment_records_data(
        &self,
        filters: &PaymentListFilters,
        cursor: Option<&str>,
    ) -> Result<PaymentRecordsPage, FinanceError> {
        if !payment_list_filters_ok(filters) {
            return Err(FinanceError::Invalid("use the payment list filters".into()));
        }
        let page = self.payment_page()?;
        payment_records_page(&page.items, filters, cursor, page.access)
    }

    pub(super) fn payment_obligations_data(&self) -> Result<PaymentObligationPage, FinanceError> {
        let payments = self.payment_page()?;
        if !payments.access.read {
            return Ok(PaymentObligationPage {
                items: Vec::new(),
                access: payments.access,
            });
        }
        let refunds = self.refund_page()?;
        let batches = self.supplier_batch_page()?;
        let mut supplier: Vec<(SupplierBatch, Vec<SupplierBatchInstruction>)> = Vec::new();
        for batch in &batches.items {
            if !matches!(batch.status.as_str(), "draft" | "approved" | "exported") {
                continue;
            }
            let detail = self
                .supplier_batch_by_id(&batch.id)?
                .ok_or_else(|| FinanceError::Unavailable("malformed supplier batch workspace".into()))?;
            supplier.push((batch.clone(), detail.items));
        }
        let items = payment_obligations(&payments.items, &refunds.items, &supplier)?;
        Ok(PaymentObligationPage {
            items,
            access: payments.access,
        })
    }

    pub(super) fn payment_workspace_by_id(&self, id: &str) -> Result<Option<PaymentWorkspace>, FinanceError> {
        if id.trim().is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company().to_owned());
        let user = self.context_user.clone();
        let stamp = ContextIdentity::stamp_with_user(&held, user.as_deref());
        let suffix = format!("/payments/{}/workspace", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["PAYMENT_NOT_FOUND"])? else {
            return Ok(None);
        };
        if !self.stamp_live(&stamp) {
            return Err(FinanceError::Unavailable(STALE_SCOPE.into()));
        }
        payment_context_of(&reply.body, company.as_deref(), user.as_deref())?;
        let data = data_of(&reply.body)?;
        let mut detail = payment_detail_of(&data, id, company.as_deref())?;
        detail.access = access_of_body(&reply.body).unwrap_or_default();
        detail.current_user_id = context_user_id(&reply.body);
        let scope = held.as_ref()
            .filter(|c| c.branch().is_none() && c.department().is_none())
            .map(|_| wire_command_key("finance-post-scope", &[&self.slug, &stamp]));
        let settlement = PaymentSettlement::from_workspace(&detail, &data, scope);
        Ok(Some(PaymentWorkspace { detail, settlement }))
    }

    pub(super) fn payment_decision(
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

    pub(super) fn payment_allocation_record(
        &self,
        id: &str,
        invoice_id: &str,
        amount: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<AllocatedPayment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = payment_allocate_body(invoice_id, amount, expected_version)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/payments/{}/allocate", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        let allocated = allocated_payment_of(&data_of(&reply.body)?, id, invoice_id.trim())?;
        if payment_create_amount_minor(amount) != Some(allocated.allocated_minor) {
            return Err(FinanceError::Unavailable("Payment allocation amount changed.".into()));
        }
        Ok(allocated)
    }

    pub(super) fn payment_reversal_record(
        &self,
        id: &str,
        period_id: &str,
        entry_date: &str,
        reason: &str,
        expected_version: i64,
        key: &str,
    ) -> Result<ReversedPayment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("payment id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = payment_reverse_body(period_id, entry_date, reason, expected_version)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/payments/{}/reverse", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        reversed_payment_of(&data_of(&reply.body)?, id, expected_version, key)
    }

    pub(super) fn create_payment_record(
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

    pub(super) fn payment_export(
        &self,
        ids: &[String],
        key: &str,
    ) -> Result<ExportedPaymentFile, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = payment_export_body(ids).map_err(FinanceError::Invalid)?;
        let wanted: Vec<String> = ids.iter().map(|id| id.trim().to_owned()).collect();
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/payments/export", &body, &extra)?;
        payment_export_of(&data_of(&reply.body)?, &wanted)
    }
}
