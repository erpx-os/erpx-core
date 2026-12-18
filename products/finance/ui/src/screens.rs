use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, AccountRef, AccrualAccount, AccrualRun, AccrualSchedule, AccrualScheduleInput,
    AccrualWorkspace, ApprovedRefund, BankPage, BankTransaction, BookAdjustment,
    BookAdjustmentLineInput, BookAdjustmentPage, BookAdjustmentPrepareInput, BookMapping, BookRule,
    BookRuleMappingInput, BookRulePrepareInput, BookWorkspace, ChartRef, CreatedAccrual,
    CreatedDimension, CreatedJournal, CreatedPeriod, DecidedAccrual, DecidedBookAdjustment,
    DecidedBookRule, DecidedDueDraft, DecidedPayment, DecidedYearClosing, DimensionCreateInput,
    DimensionValueInput, DueDraft, DueDraftPage, DueDraftScheduleInput, EditedJournal,
    FinanceError, FinancePort, Invoice, InvoiceDetail, InvoicePage, Journal, JournalDetail,
    JournalDraftInput, JournalLine, JournalLineDraft, JournalPage, Payment, PaymentCandidate,
    PaymentDetail, PaymentPage, PeriodCloseResult, PeriodCloseWorkspace, PeriodCreateInput,
    PeriodPage, PeriodRef, PostedAccrualRun, PostedJournal, PreparedAccrualRun,
    PreparedBookAdjustment, PreparedBookRule, PreparedRefundInstruction, PreparedYearClosing,
    Reconciled, Refund, RefundAccountRef, RefundDetail, RefundInstructionInput, RefundPage,
    RefundPayoutContext, ReversedBookAdjustment, ReversedJournal, ScheduledDueDraft, Voided,
    YearClosing, YearClosingAccount, YearClosingPrepareInput, YearClosingWorkspace,
    accrual_create_key, accrual_decision_key, accrual_post_key, accrual_prepare_key,
    adjustment_decision_key, adjustment_prepare_key, adjustment_reverse_key, approve_key,
    book_decision_key, book_prepare_key, command_key, create_key, dimension_key, draft_totals,
    due_decision_key, due_schedule_key, edit_key, minor_text, parse_fx_micros, parse_minor,
    payment_decision_key, period_action, period_create_key, period_decision_key,
    post_command_key, reconcile_key, refund_instruction_key, reverse_key, valid_date,
    validate_accrual_create, validate_accrual_decision, validate_adjustment_decision,
    validate_adjustment_reverse, validate_approve, validate_book_adjustment_prepare,
    validate_book_decision, validate_book_prepare, validate_decision, validate_dimension,
    validate_due_decision, validate_due_schedule, validate_journal, validate_journal_edit,
    validate_period_cancel, validate_period_create, validate_period_proof,
    validate_refund_instruction, validate_year_closing_decision, validate_year_closing_prepare,
    year_action, year_closing_decision_key, year_closing_prepare_key,
};

const CSS: &str = include_str!("finance.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a FinanceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, FinanceError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &FinanceError) -> String {
    match error {
        FinanceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        FinanceError::Forbidden(message) if !message.trim().is_empty() => message.clone(),
        FinanceError::Forbidden(_) => "Permission denied.".to_owned(),
        FinanceError::NotFound => "That record was not found.".to_owned(),
        FinanceError::Conflict(message) if !message.trim().is_empty() => {
            format!("{message} Refresh the record, then try again.")
        }
        FinanceError::Conflict(_) => {
            "This record changed since it was loaded. Refresh the record, then try again."
                .to_owned()
        }
        FinanceError::Unavailable(message) => message.clone(),
        FinanceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &FinanceError) -> bool {
    matches!(
        error,
        FinanceError::Unauthorized | FinanceError::Unavailable(_)
    )
}

pub fn invoice_row(invoice: &Invoice) -> Row {
    Row {
        id: invoice.id.clone(),
        title: invoice.number.clone(),
        sub: join_bits(&[&invoice.counterparty, &invoice.state]),
        amount: money(invoice.total_minor, &invoice.currency),
    }
}

pub fn journal_row(journal: &Journal) -> Row {
    Row {
        id: journal.id.clone(),
        title: journal.number.clone(),
        sub: join_bits(&[&journal.memo, &journal.state]),
        amount: money(journal.total_minor, &journal.currency),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn invoice_rows(page: &InvoicePage) -> Vec<Row> {
    page.items.iter().map(invoice_row).collect()
}

pub fn journal_rows(page: &JournalPage) -> Vec<Row> {
    page.items.iter().map(journal_row).collect()
}

pub fn merge_invoices(base: &[Invoice], extra: &[Invoice], incoming: &[Invoice]) -> Vec<Invoice> {
    let mut seen: Vec<String> = base
        .iter()
        .chain(extra.iter())
        .map(|item| item.id.clone())
        .collect();
    let mut merged = extra.to_vec();
    for item in incoming {
        if !seen.contains(&item.id) {
            seen.push(item.id.clone());
            merged.push(item.clone());
        }
    }
    merged
}

pub fn merge_journals(base: &[Journal], extra: &[Journal], incoming: &[Journal]) -> Vec<Journal> {
    let mut seen: Vec<String> = base
        .iter()
        .chain(extra.iter())
        .map(|item| item.id.clone())
        .collect();
    let mut merged = extra.to_vec();
    for item in incoming {
        if !seen.contains(&item.id) {
            seen.push(item.id.clone());
            merged.push(item.clone());
        }
    }
    merged
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "fin-head",
            p { class: "fin-eyebrow", "Finance · {slug}" }
            h1 { class: "fin-title", "{title}" }
        }
    }
}

fn fail_block(error: &FinanceError, retry: Callback<()>) -> Element {
    if *error == FinanceError::Unauthorized {
        rsx! {
            div { class: "fin-signin", role: "alert",
                p { class: "fin-signin-title", "Sign-in required" }
                p { class: "fin-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "fin-btn fin-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "fin-load-error",
                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "fin-btn fin-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn invoice_detail(detail: &InvoiceDetail) -> Element {
    let invoice = &detail.invoice;
    let version = if detail.version >= 1 {
        detail.version.to_string()
    } else {
        "Not returned".to_owned()
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{invoice.number}" } }
            div { class: "fin-field", dt { "Counterparty" } dd { "{invoice.counterparty}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(invoice.total_minor, &invoice.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{invoice.state}" } }
            div { class: "fin-field", dt { "Version" } dd { "{version}" } }
        }
    }
}

fn void_shape(detail: &InvoiceDetail) -> bool {
    detail.invoice.state == "draft"
        && (1..=9_007_199_254_740_990).contains(&detail.version)
        && detail.kind == "receivable"
        && detail.source_type == "standalone"
}

pub fn can_void(detail: &InvoiceDetail) -> bool {
    void_shape(detail) && detail.access.can_write()
}

pub fn void_note(detail: &InvoiceDetail) -> Option<String> {
    if detail.invoice.state == "voided" {
        Some("This invoice was voided.".to_owned())
    } else if void_shape(detail) && !detail.access.can_write() {
        Some(
            "Your role can view this invoice but cannot void it. Voiding needs the finance.write permission."
                .to_owned(),
        )
    } else if detail.invoice.state == "draft" && !can_void(detail) {
        Some("Only standalone draft sales invoices can be voided here.".to_owned())
    } else {
        None
    }
}

pub fn void_notice(voided: &Voided) -> String {
    format!(
        "Voided — server confirms {} (version {}).",
        voided.status, voided.version
    )
}

fn journal_detail(journal: &Journal) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{journal.number}" } }
            div { class: "fin-field", dt { "Memo" } dd { "{journal.memo}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(journal.total_minor, &journal.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{journal.state}" } }
        }
    }
}

pub fn line_account_label(line: &JournalLine, index: usize) -> String {
    let code = line.account_code.trim();
    let name = line.account_name.trim();
    let account_id = line.account_id.trim();
    if !code.is_empty() && !name.is_empty() {
        format!("{code} · {name}")
    } else if !code.is_empty() {
        code.to_owned()
    } else if !name.is_empty() {
        name.to_owned()
    } else if !account_id.is_empty() {
        account_id.to_owned()
    } else {
        format!("Line {}", index + 1)
    }
}

pub fn line_desc(line: &JournalLine) -> String {
    let text = line.description.trim();
    if text.is_empty() {
        "—".to_owned()
    } else {
        text.to_owned()
    }
}

pub fn balance_line(detail: &JournalDetail) -> String {
    if detail.lines.is_empty() {
        "No lines returned — balance cannot be checked.".to_owned()
    } else if detail.balanced() {
        "Balanced — debits equal credits.".to_owned()
    } else {
        format!(
            "Out of balance by {}",
            money(detail.gap_minor(), &detail.journal.currency)
        )
    }
}

pub fn review_line(reviewed: usize, total: usize, balanced: bool) -> String {
    if total == 0 {
        "Nothing to review yet.".to_owned()
    } else if reviewed == total && balanced {
        "All lines reviewed and totals balance. Review marks stay on this device and do not post anything.".to_owned()
    } else if reviewed == total {
        "All lines reviewed, but totals do not balance yet.".to_owned()
    } else {
        format!("{reviewed} of {total} lines reviewed")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineForm {
    pub account_id: String,
    pub description: String,
    pub debit: String,
    pub credit: String,
}

impl LineForm {
    pub fn blank() -> Self {
        Self {
            account_id: String::new(),
            description: String::new(),
            debit: String::new(),
            credit: String::new(),
        }
    }
}

pub fn form_totals(lines: &[LineForm]) -> Option<(i64, i64)> {
    let mut debit = 0i64;
    let mut credit = 0i64;
    for line in lines {
        let debit_amt = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit)?
        };
        let credit_amt = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit)?
        };
        debit = debit.checked_add(debit_amt)?;
        credit = credit.checked_add(credit_amt)?;
    }
    Some((debit, credit))
}

pub fn create_perm_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view journals but cannot create them. Creating needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn build_journal_draft(
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    fx_rate: &str,
    memo: &str,
    base_currency: &str,
    lines: &[LineForm],
) -> Result<JournalDraftInput, String> {
    if chart_id.trim().is_empty() {
        return Err("Choose a chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose a period.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Use a valid entry date (YYYY-MM-DD).".into());
    }
    let currency_code = currency.trim().to_uppercase();
    if currency_code.len() != 3 || !currency_code.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    if memo.chars().count() > 2000 {
        return Err("Memo must be at most 2,000 characters.".into());
    }
    if !(2..=500).contains(&lines.len()) {
        return Err("A journal needs at least two lines.".into());
    }
    let base = base_currency.trim().to_uppercase();
    let fx = if currency_code == base {
        None
    } else if parse_fx_micros(fx_rate).is_none() {
        if fx_rate.trim().is_empty() {
            return Err(format!(
                "Enter the exchange rate to {base} for {currency_code}."
            ));
        }
        return Err(
            "Exchange rate must be a positive number with at most six decimal places.".into(),
        );
    } else {
        Some(fx_rate.trim().to_owned())
    };
    let mut draft_lines = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if line.account_id.trim().is_empty() {
            return Err(format!("Line {}: choose an account.", index + 1));
        }
        if line.description.chars().count() > 500 {
            return Err(format!("Line {}: description is too long.", index + 1));
        }
        let debit = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit).ok_or_else(|| {
                format!(
                    "Line {}: debit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        let credit = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit).ok_or_else(|| {
                format!(
                    "Line {}: credit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        if (debit > 0) == (credit > 0) {
            return Err(format!(
                "Line {}: enter exactly one of debit or credit.",
                index + 1
            ));
        }
        draft_lines.push(JournalLineDraft {
            account_id: line.account_id.trim().to_owned(),
            description: line.description.trim().to_owned(),
            debit_minor: debit,
            credit_minor: credit,
        });
    }
    let input = JournalDraftInput {
        chart_id: chart_id.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        currency: currency_code,
        fx_rate: fx,
        memo: memo.trim().to_owned(),
        lines: draft_lines,
    };
    validate_journal(&input, base_currency)?;
    Ok(input)
}

pub fn created_notice(created: &CreatedJournal, currency: &str) -> String {
    format!(
        "Journal {} created — server confirms status {} (version {}), total {} · book currency {}.",
        created.number,
        created.status,
        created.version,
        money(created.debit_minor, currency),
        created.base_currency
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditBasis {
    pub version: i64,
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub fx_rate_micros: Option<i64>,
}

pub fn edit_basis(detail: &JournalDetail) -> Option<EditBasis> {
    if detail.journal.state != "draft"
        || detail.source_type.as_deref() != Some("manual")
        || detail.source_id.is_some()
        || detail.is_opening != Some(false)
    {
        return None;
    }
    let version = detail.version?;
    if version < 1 {
        return None;
    }
    let entry_date = detail.entry_date.clone()?;
    if !valid_date(entry_date.trim()) {
        return None;
    }
    Some(EditBasis {
        version,
        chart_id: detail.chart_id.clone()?,
        period_id: detail.period_id.clone()?,
        entry_date,
        currency: detail.journal.currency.clone(),
        fx_rate_micros: detail.fx_rate_micros,
    })
}

pub fn can_correct(detail: &JournalDetail) -> bool {
    edit_basis(detail).is_some() && detail.access.can_write()
}

pub fn correct_note(detail: &JournalDetail) -> Option<String> {
    if can_correct(detail) {
        None
    } else if edit_basis(detail).is_some() && !detail.access.can_write() {
        Some(
            "Your role can view this journal but cannot correct it. Correcting needs the finance.write permission."
                .to_owned(),
        )
    } else if detail.journal.state == "draft" {
        Some(
            "Only the current manual draft can be corrected here, with its chart and currency unchanged."
                .to_owned(),
        )
    } else {
        Some("Only draft manual journals can be corrected here.".to_owned())
    }
}

fn lines_match(submitted: &[JournalLineDraft], detail: &JournalDetail) -> bool {
    submitted.len() == detail.lines.len()
        && submitted
            .iter()
            .zip(detail.lines.iter())
            .all(|(sent, found)| {
                sent.account_id.trim() == found.account_id
                    && sent.debit_minor == found.debit_minor
                    && sent.credit_minor == found.credit_minor
            })
}

pub fn confirm_create(
    created: &CreatedJournal,
    submitted: &JournalDraftInput,
    detail: &JournalDetail,
) -> Result<(), String> {
    if created.debit_minor <= 0 || created.debit_minor != created.credit_minor {
        return Err("Confirmation mismatch: the server confirmation was not balanced.".into());
    }
    if draft_totals(&submitted.lines) != Some((created.debit_minor, created.credit_minor)) {
        return Err(
            "Confirmation mismatch: the confirmed totals do not match the prepared journal.".into(),
        );
    }
    if detail.journal.id != created.id {
        return Err("Confirmation mismatch: the journal record is a different journal.".into());
    }
    if detail.journal.number != created.number {
        return Err("Confirmation mismatch: the journal record number differs.".into());
    }
    if !detail
        .journal
        .currency
        .eq_ignore_ascii_case(submitted.currency.trim())
    {
        return Err("Confirmation mismatch: the journal record currency differs.".into());
    }
    if detail.debit_total != created.debit_minor || detail.credit_total != created.credit_minor {
        return Err(
            "Confirmation mismatch: the journal record totals do not match the confirmed journal."
                .into(),
        );
    }
    if !lines_match(&submitted.lines, detail) {
        return Err(
            "Confirmation mismatch: the journal record lines do not match the prepared journal."
                .into(),
        );
    }
    Ok(())
}

pub fn confirm_correction(
    edited: &EditedJournal,
    submitted: &JournalDraftInput,
    detail: &JournalDetail,
) -> Result<(), String> {
    if edited.status != "draft" {
        return Err("Confirmation mismatch: the corrected journal is not a draft.".into());
    }
    if detail.journal.id != edited.id {
        return Err("Confirmation mismatch: the journal record is a different journal.".into());
    }
    if detail.journal.state != "draft" {
        return Err("Confirmation mismatch: the journal record is not a draft.".into());
    }
    if !detail
        .journal
        .currency
        .eq_ignore_ascii_case(submitted.currency.trim())
    {
        return Err("Confirmation mismatch: the journal record currency differs.".into());
    }
    if detail.chart_id.as_deref() != Some(submitted.chart_id.trim()) {
        return Err("Confirmation mismatch: the journal record chart changed.".into());
    }
    if draft_totals(&submitted.lines) != Some((detail.debit_total, detail.credit_total)) {
        return Err(
            "Confirmation mismatch: the journal record totals do not match the corrected journal."
                .into(),
        );
    }
    if !lines_match(&submitted.lines, detail) {
        return Err(
            "Confirmation mismatch: the journal record lines do not match the corrected journal."
                .into(),
        );
    }
    Ok(())
}

pub fn correction_receipt_line(
    edited: &EditedJournal,
    number: &str,
    input: &JournalDraftInput,
) -> String {
    let total = draft_totals(&input.lines)
        .map(|(debit, _)| money(debit, &input.currency))
        .unwrap_or_else(|| input.currency.clone());
    format!(
        "Journal {number} corrected — server confirms status {} (version {}), total {}.",
        edited.status, edited.version, total
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReverseBasis {
    pub version: i64,
    pub entry_date: String,
    pub currency: String,
}

pub fn reverse_basis(detail: &JournalDetail) -> Option<ReverseBasis> {
    if detail.journal.state != "posted" {
        return None;
    }
    if !matches!(
        detail.source_type.as_deref(),
        Some("manual" | "opening_import" | "reversal")
    ) {
        return None;
    }
    let version = detail.version?;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    if detail.lines.len() < 2 || !detail.balanced() {
        return None;
    }
    let entry_date = detail.entry_date.clone()?;
    if !valid_date(entry_date.trim()) {
        return None;
    }
    Some(ReverseBasis {
        version,
        entry_date,
        currency: detail.journal.currency.clone(),
    })
}

pub fn can_reverse(detail: &JournalDetail) -> bool {
    reverse_basis(detail).is_some() && detail.access.can_write()
}

pub fn reverse_note(detail: &JournalDetail) -> Option<String> {
    if can_reverse(detail) {
        None
    } else if reverse_basis(detail).is_some() && !detail.access.can_write() {
        Some(
            "Your role can view this journal but cannot reverse it. Reversing needs the finance.write permission."
                .to_owned(),
        )
    } else if detail.journal.state == "reversed" {
        Some("This journal was already reversed.".to_owned())
    } else if detail.journal.state == "posted" {
        Some(
            "Only a balanced posted journal with a recorded version and entry date can be reversed here. Other journals are reversed at their originating document."
                .to_owned(),
        )
    } else {
        Some("Only posted journals can be reversed here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReverseDraft {
    pub journal_id: String,
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub memo: Option<String>,
    pub currency: String,
    pub debit_minor: i64,
    pub original_lines: Vec<JournalLine>,
}

pub fn build_reverse(
    detail: &JournalDetail,
    periods: &[PeriodRef],
    period_id: &str,
    entry_date: &str,
    memo: &str,
) -> Result<ReverseDraft, String> {
    if !can_reverse(detail) {
        return Err(reverse_note(detail)
            .unwrap_or_else(|| "Refresh the journal, then reverse it again.".to_owned()));
    }
    let Some(basis) = reverse_basis(detail) else {
        return Err(reverse_note(detail)
            .unwrap_or_else(|| "Refresh the journal, then reverse it again.".to_owned()));
    };
    let wanted_period = period_id.trim();
    if wanted_period.is_empty() {
        return Err("Choose an open period for the reversal.".into());
    }
    let Some(period) = periods.iter().find(|item| item.id == wanted_period) else {
        return Err(
            "That period is not open. Refresh the periods, then prepare the reversal again.".into(),
        );
    };
    let wanted_date = entry_date.trim();
    if !valid_date(wanted_date) {
        return Err("Choose a valid reversal date.".into());
    }
    if wanted_date < basis.entry_date.as_str() {
        return Err(format!(
            "The reversal date cannot be before the original entry date ({}).",
            basis.entry_date
        ));
    }
    if !valid_date(period.start_date.trim())
        || !valid_date(period.end_date.trim())
        || wanted_date < period.start_date.trim()
        || wanted_date > period.end_date.trim()
    {
        return Err(format!(
            "Choose a reversal date inside the selected period ({} to {}).",
            period.start_date, period.end_date
        ));
    }
    let memo = memo.trim();
    Ok(ReverseDraft {
        journal_id: detail.journal.id.clone(),
        expected_version: basis.version,
        period_id: wanted_period.to_owned(),
        entry_date: wanted_date.to_owned(),
        memo: if memo.is_empty() {
            None
        } else {
            Some(memo.to_owned())
        },
        currency: basis.currency,
        debit_minor: detail.debit_total,
        original_lines: detail.lines.clone(),
    })
}

pub fn period_date_block(
    periods: &[PeriodRef],
    period_id: &str,
    entry_date: &str,
) -> Option<String> {
    let period = periods.iter().find(|item| item.id == period_id.trim())?;
    let wanted = entry_date.trim();
    if !valid_date(period.start_date.trim())
        || !valid_date(period.end_date.trim())
        || wanted < period.start_date.trim()
        || wanted > period.end_date.trim()
    {
        return Some(format!(
            "Choose an entry date inside the selected period ({} to {}).",
            period.start_date, period.end_date
        ));
    }
    None
}

pub fn reverse_notice(
    reversed: &ReversedJournal,
    number: &str,
    debit_minor: i64,
    currency: &str,
) -> String {
    format!(
        "Journal {number} reversed — server confirms reversal journal {} for the original journal, total {}.",
        reversed.reversal_journal_id,
        money(debit_minor, currency)
    )
}

pub fn confirm_reverse(
    reversed: &ReversedJournal,
    draft: &ReverseDraft,
    original_found: &JournalDetail,
    reversal_found: &JournalDetail,
) -> Result<(), String> {
    if reversed.reversed_journal_id != draft.journal_id {
        return Err(
            "Confirmation mismatch: the confirmed reversal is for a different journal.".into(),
        );
    }
    if original_found.journal.id != draft.journal_id {
        return Err("Confirmation mismatch: the journal record is a different journal.".into());
    }
    if original_found.journal.state != "reversed" {
        return Err("Confirmation mismatch: the journal record is not reversed.".into());
    }
    let wanted_version = draft
        .expected_version
        .checked_add(1)
        .ok_or("Confirmation mismatch: the journal version overflowed.")?;
    if original_found.version != Some(wanted_version) {
        return Err("Confirmation mismatch: the journal record version differs.".into());
    }
    if reversal_found.journal.id != reversed.reversal_journal_id {
        return Err("Confirmation mismatch: the reversal record is a different journal.".into());
    }
    if reversal_found.journal.state != "posted" {
        return Err("Confirmation mismatch: the reversal record is not posted.".into());
    }
    if !reversal_found
        .journal
        .currency
        .eq_ignore_ascii_case(&draft.currency)
    {
        return Err("Confirmation mismatch: the reversal record currency differs.".into());
    }
    if reversal_found.lines.len() < 2
        || !reversal_found.balanced()
        || reversal_found.debit_total != draft.debit_minor
        || reversal_found.credit_total != draft.debit_minor
    {
        return Err(
            "Confirmation mismatch: the reversal record totals do not match the original journal."
                .into(),
        );
    }
    let inverse = reversal_found.lines.len() == draft.original_lines.len()
        && reversal_found
            .lines
            .iter()
            .zip(draft.original_lines.iter())
            .all(|(found, sent)| {
                found.account_id == sent.account_id
                    && found.description == sent.description
                    && found.debit_minor == sent.credit_minor
                    && found.credit_minor == sent.debit_minor
            });
    if !inverse {
        return Err(
            "Confirmation mismatch: the reversal record lines are not the exact inverse.".into(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedReverse {
    input: ReverseDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReverseAttempt {
    key: String,
    input: ReverseDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReverseReceipt {
    reversed: ReversedJournal,
    input: ReverseDraft,
}

fn held_reverse_uncertain(
    held: Option<&PreparedReverse>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_reverse_line(held: &PreparedReverse) -> String {
    format!(
        "Result unknown: this reversal may already have applied. Try again resends exactly this reversal (total {}) under the same reference, so it cannot post twice. Terms are locked until this resolves — reopen this journal to see whether it landed before changing anything.",
        money(held.input.debit_minor, &held.input.currency)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostBasis {
    pub version: i64,
    pub entry_date: String,
    pub currency: String,
}

pub fn post_basis(detail: &JournalDetail) -> Option<PostBasis> {
    if !matches!(detail.journal.state.as_str(), "draft" | "in_review") {
        return None;
    }
    let version = detail.version?;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    if detail.lines.len() < 2 || !detail.balanced() {
        return None;
    }
    let entry_date = detail.entry_date.clone()?;
    if !valid_date(entry_date.trim()) {
        return None;
    }
    Some(PostBasis {
        version,
        entry_date,
        currency: detail.journal.currency.clone(),
    })
}

pub fn can_post(detail: &JournalDetail) -> bool {
    post_basis(detail).is_some()
        && detail.access.can_write()
        && detail.access.can_approve()
}

pub fn post_note(detail: &JournalDetail) -> Option<String> {
    if can_post(detail) {
        None
    } else if post_basis(detail).is_some()
        && (!detail.access.can_write() || !detail.access.can_approve())
    {
        Some(
            "Your role can view this journal but cannot post it. Posting needs the finance.write and finance.approve permissions."
                .to_owned(),
        )
    } else if detail.journal.state == "posted" {
        Some("This journal is already posted.".to_owned())
    } else if detail.journal.state == "reversed" {
        Some("This journal was reversed and cannot be posted.".to_owned())
    } else if matches!(detail.journal.state.as_str(), "draft" | "in_review") {
        Some(
            "Only a balanced journal with a recorded version and entry date can be posted here."
                .to_owned(),
        )
    } else {
        Some("Only draft or in-review journals can be posted here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostDraft {
    pub journal_id: String,
    pub expected_version: i64,
    pub entry_date: String,
    pub currency: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub original_lines: Vec<JournalLine>,
}

pub fn build_post(detail: &JournalDetail) -> Result<PostDraft, String> {
    if !can_post(detail) {
        return Err(post_note(detail)
            .unwrap_or_else(|| "Refresh the journal, then post it again.".to_owned()));
    }
    let Some(basis) = post_basis(detail) else {
        return Err(post_note(detail)
            .unwrap_or_else(|| "Refresh the journal, then post it again.".to_owned()));
    };
    Ok(PostDraft {
        journal_id: detail.journal.id.clone(),
        expected_version: basis.version,
        entry_date: basis.entry_date,
        currency: basis.currency,
        debit_minor: detail.debit_total,
        credit_minor: detail.credit_total,
        original_lines: detail.lines.clone(),
    })
}

pub fn post_notice(
    posted: &PostedJournal,
    number: &str,
    debit_minor: i64,
    currency: &str,
) -> String {
    format!(
        "Journal {number} posted — server confirms status {} (version {}), total {}.",
        posted.status,
        posted.version,
        money(debit_minor, currency)
    )
}

pub fn confirm_post(
    posted: &PostedJournal,
    draft: &PostDraft,
    found: &JournalDetail,
) -> Result<(), String> {
    if posted.id != draft.journal_id {
        return Err(
            "Confirmation mismatch: the confirmed posting is for a different journal.".into(),
        );
    }
    if found.journal.id != draft.journal_id {
        return Err("Confirmation mismatch: the journal record is a different journal.".into());
    }
    if found.journal.state != "posted" {
        return Err("Confirmation mismatch: the journal record is not posted.".into());
    }
    let wanted_version = draft
        .expected_version
        .checked_add(1)
        .ok_or("Confirmation mismatch: the journal version overflowed.")?;
    if found.version != Some(wanted_version) {
        return Err("Confirmation mismatch: the journal record version differs.".into());
    }
    if !found.journal.currency.eq_ignore_ascii_case(&draft.currency) {
        return Err("Confirmation mismatch: the journal record currency differs.".into());
    }
    if found.debit_total != draft.debit_minor || found.credit_total != draft.credit_minor {
        return Err(
            "Confirmation mismatch: the journal record totals do not match the posted journal."
                .into(),
        );
    }
    let same_lines = found.lines.len() == draft.original_lines.len()
        && found
            .lines
            .iter()
            .zip(draft.original_lines.iter())
            .all(|(got, sent)| {
                got.account_id == sent.account_id
                    && got.description == sent.description
                    && got.debit_minor == sent.debit_minor
                    && got.credit_minor == sent.credit_minor
            });
    if !same_lines {
        return Err(
            "Confirmation mismatch: the journal record lines do not match the posted journal."
                .into(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PostAttempt {
    key: String,
    input: PostDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PostReceipt {
    posted: PostedJournal,
    input: PostDraft,
}

fn held_post_uncertain(key: &str, failed: Option<&(String, FinanceError)>) -> bool {
    let Some((failed_key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    failed_key.as_str() == key
}

fn uncertain_post_line(draft: &PostDraft) -> String {
    format!(
        "Result unknown: this posting may already have applied. Try again resends exactly this posting (total {}) under the same reference, so it cannot post twice. Reopen this journal to see whether it landed before doing anything else with it.",
        money(draft.debit_minor, &draft.currency)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconcileDraft {
    pub transaction_id: String,
    pub expected_version: i64,
    pub matched_id: String,
    pub proof: String,
}

pub fn bank_row(txn: &BankTransaction) -> Row {
    let title = if txn.external_id.trim().is_empty() {
        txn.id.clone()
    } else {
        txn.external_id.clone()
    };
    Row {
        id: txn.id.clone(),
        title,
        sub: join_bits(&[&txn.transaction_date, &txn.description, &txn.match_status]),
        amount: money(txn.amount_minor, &txn.currency),
    }
}

pub fn bank_rows(page: &BankPage) -> Vec<Row> {
    page.items.iter().map(bank_row).collect()
}

pub fn can_reconcile_txn(txn: &BankTransaction) -> bool {
    txn.version >= 1 && matches!(txn.match_status.as_str(), "unmatched" | "proposed")
}

pub fn reconcile_perm_note(access: &Access) -> Option<String> {
    if access.can_approve() {
        None
    } else {
        Some(
            "Your role can view bank rows but cannot match them. Matching needs the finance.approve permission."
                .to_owned(),
        )
    }
}

pub fn can_reconcile(access: &Access, txn: &BankTransaction) -> bool {
    can_reconcile_txn(txn) && access.can_approve()
}

pub fn txn_note(txn: &BankTransaction) -> Option<String> {
    if can_reconcile_txn(txn) {
        None
    } else if txn.match_status == "matched" {
        Some("This bank row is already matched.".to_owned())
    } else if txn.match_status == "ignored" {
        Some("This bank row is ignored and cannot be matched.".to_owned())
    } else {
        Some("Only unmatched or proposed bank rows can be reconciled here.".to_owned())
    }
}

pub fn candidate_signed_minor(candidate: &PaymentCandidate) -> Option<i64> {
    if candidate.kind == "receipt" {
        Some(candidate.amount_minor)
    } else {
        candidate
            .amount_minor
            .checked_sub(candidate.withheld_minor)
            .map(|value| -value)
    }
}

pub fn candidate_block(txn: &BankTransaction, candidate: &PaymentCandidate) -> Option<String> {
    if !matches!(candidate.status.as_str(), "released" | "settled") {
        return Some("Payment is not released or settled.".to_owned());
    }
    if candidate.currency != txn.currency {
        return Some("Payment currency differs from this bank row.".to_owned());
    }
    if candidate.bank_account.as_deref() != Some(txn.bank_account.as_str()) {
        return Some("Payment uses a different bank account.".to_owned());
    }
    if candidate_signed_minor(candidate) != Some(txn.amount_minor) {
        return Some("Payment amount does not match this bank row.".to_owned());
    }
    None
}

pub fn build_reconcile(
    access: &Access,
    txn: &BankTransaction,
    candidates: &[PaymentCandidate],
    matched_id: &str,
    proof: &str,
) -> Result<ReconcileDraft, String> {
    if let Some(note) = reconcile_perm_note(access) {
        if can_reconcile_txn(txn) {
            return Err(note);
        }
    }
    if !can_reconcile_txn(txn) {
        return Err(txn_note(txn)
            .unwrap_or_else(|| "Refresh the bank row, then reconcile it again.".to_owned()));
    }
    let wanted = matched_id.trim();
    if wanted.is_empty() {
        return Err("Choose a released payment to match.".into());
    }
    let Some(found) = candidates.iter().find(|candidate| candidate.id == wanted) else {
        return Err("That payment is no longer available to match. Refresh the bank row.".into());
    };
    if let Some(block) = candidate_block(txn, found) {
        return Err(block);
    }
    if proof.trim().is_empty() {
        return Err("Add review evidence for this match.".into());
    }
    Ok(ReconcileDraft {
        transaction_id: txn.id.clone(),
        expected_version: txn.version,
        matched_id: wanted.to_owned(),
        proof: proof.trim().to_owned(),
    })
}

pub fn reconcile_notice(reconciled: &Reconciled) -> String {
    format!(
        "Bank row matched — server confirms status {} (version {}), matched payment {}.",
        reconciled.status, reconciled.version, reconciled.matched_id
    )
}

pub fn confirm_reconcile(
    reconciled: &Reconciled,
    draft: &ReconcileDraft,
    found: &BankTransaction,
) -> Result<(), String> {
    if reconciled.id != draft.transaction_id {
        return Err(
            "Confirmation mismatch: the confirmed match is for a different bank row.".into(),
        );
    }
    if reconciled.matched_id != draft.matched_id {
        return Err("Confirmation mismatch: the confirmed payment differs.".into());
    }
    if draft.expected_version.checked_add(1) != Some(reconciled.version) {
        return Err("Confirmation mismatch: the confirmed version differs.".into());
    }
    if found.id != reconciled.id {
        return Err("Confirmation mismatch: the bank record is a different bank row.".into());
    }
    if found.match_status != "matched" {
        return Err("Confirmation mismatch: the bank record is not matched.".into());
    }
    if found.version != reconciled.version {
        return Err("Confirmation mismatch: the bank record version differs.".into());
    }
    if found.matched_type.as_deref() != Some("payment") {
        return Err("Confirmation mismatch: the bank record match type differs.".into());
    }
    if found.matched_id.as_deref() != Some(draft.matched_id.as_str()) {
        return Err("Confirmation mismatch: the bank record payment differs.".into());
    }
    Ok(())
}

pub fn refund_row(refund: &Refund) -> Row {
    let title = if refund.number.trim().is_empty() {
        refund.id.clone()
    } else {
        refund.number.clone()
    };
    Row {
        id: refund.id.clone(),
        title,
        sub: join_bits(&[&refund.counterparty, &refund.status]),
        amount: money(refund.amount_minor, &refund.currency),
    }
}

pub fn refund_rows(page: &RefundPage) -> Vec<Row> {
    page.items.iter().map(refund_row).collect()
}

pub fn approve_basis(detail: &RefundDetail) -> Option<i64> {
    if detail.refund.status != "pending" || !detail.can_approve {
        return None;
    }
    let version = detail.refund.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_approve_refund(detail: &RefundDetail) -> bool {
    approve_basis(detail).is_some() && detail.access.read && detail.access.can_approve()
}

pub fn approve_note(detail: &RefundDetail) -> Option<String> {
    if can_approve_refund(detail) {
        None
    } else if detail.refund.status == "approved" {
        Some("This refund is already approved.".to_owned())
    } else if detail.refund.status == "settled" {
        Some("This refund is settled.".to_owned())
    } else if detail.refund.status == "pending" && !detail.can_approve {
        Some(
            "Only a reviewer other than the refund creator or return requester can approve this refund."
                .to_owned(),
        )
    } else if detail.refund.status == "pending"
        && !(detail.access.read && detail.access.can_approve())
    {
        Some(
            "Your role can view this refund but cannot approve it. Approving needs the finance.read and finance.approve permissions."
                .to_owned(),
        )
    } else if detail.refund.status == "pending" {
        Some("Only a pending refund with a recorded version can be approved here.".to_owned())
    } else {
        Some("Only pending refunds can be approved here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApproveDraft {
    pub refund_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub beneficiary_name: String,
    pub beneficiary_account: String,
    pub amount_minor: i64,
    pub currency: String,
    pub number: String,
}

pub fn build_approve(
    detail: &RefundDetail,
    reason: &str,
    beneficiary_name: &str,
    beneficiary_account: &str,
) -> Result<ApproveDraft, String> {
    if !can_approve_refund(detail) {
        return Err(approve_note(detail)
            .unwrap_or_else(|| "Refresh the refund, then approve it again.".to_owned()));
    }
    let version = approve_basis(detail)
        .ok_or_else(|| "Refresh the refund, then approve it again.".to_owned())?;
    validate_approve(version, reason, beneficiary_name, beneficiary_account)?;
    Ok(ApproveDraft {
        refund_id: detail.refund.id.clone(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        beneficiary_name: beneficiary_name.trim().to_owned(),
        beneficiary_account: beneficiary_account.trim().to_owned(),
        amount_minor: detail.refund.amount_minor,
        currency: detail.refund.currency.clone(),
        number: detail.refund.number.clone(),
    })
}

pub fn approve_notice(
    approved: &ApprovedRefund,
    number: &str,
    amount_minor: i64,
    currency: &str,
) -> String {
    format!(
        "Refund {number} approved — server confirms status {} (version {}), amount {}.",
        approved.status,
        approved.version,
        money(amount_minor, currency)
    )
}

pub fn confirm_approve(
    approved: &ApprovedRefund,
    draft: &ApproveDraft,
    found: &RefundDetail,
) -> Result<(), String> {
    if approved.id != draft.refund_id {
        return Err(
            "Confirmation mismatch: the confirmed approval is for a different refund.".into(),
        );
    }
    if found.refund.id != draft.refund_id {
        return Err("Confirmation mismatch: the refund record is a different refund.".into());
    }
    if found.refund.status != "approved" {
        return Err("Confirmation mismatch: the refund record is not approved.".into());
    }
    let wanted_version = draft
        .expected_version
        .checked_add(1)
        .ok_or("Confirmation mismatch: the refund version overflowed.")?;
    if found.refund.version != wanted_version {
        return Err("Confirmation mismatch: the refund record version differs.".into());
    }
    if !found.refund.currency.eq_ignore_ascii_case(&draft.currency) {
        return Err("Confirmation mismatch: the refund record currency differs.".into());
    }
    if found.refund.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the refund record amount differs.".into());
    }
    if found.refund.beneficiary_name.as_deref() != Some(draft.beneficiary_name.as_str()) {
        return Err("Confirmation mismatch: the refund beneficiary name differs.".into());
    }
    if found.refund.beneficiary_account.as_deref() != Some(draft.beneficiary_account.as_str()) {
        return Err("Confirmation mismatch: the refund beneficiary account differs.".into());
    }
    Ok(())
}

pub fn refund_prepare_basis(detail: &RefundDetail) -> Option<i64> {
    if detail.refund.status != "approved" || !detail.can_pay {
        return None;
    }
    let version = detail.refund.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_prepare_refund(detail: &RefundDetail) -> bool {
    refund_prepare_basis(detail).is_some() && detail.access.read && detail.access.pay
}

pub fn refund_prepare_note(detail: &RefundDetail) -> Option<String> {
    if can_prepare_refund(detail) {
        None
    } else if detail.refund.status == "settled" {
        Some("This refund is settled.".to_owned())
    } else if detail.refund.status == "pending" {
        Some("Approve this refund first, then prepare its payout instruction.".to_owned())
    } else if detail.refund.status == "approved" && !detail.can_pay {
        Some(
            "Only a treasury officer other than the refund creator or approver can prepare this payout. Preparing needs the finance.pay permission on a company assignment."
                .to_owned(),
        )
    } else if detail.refund.status == "approved" && !(detail.access.read && detail.access.pay) {
        Some(
            "Your role can view this refund but cannot prepare its payout. Preparing needs the finance.read and finance.pay permissions."
                .to_owned(),
        )
    } else if detail.refund.status == "approved" {
        Some("Only an approved refund with a recorded version can be prepared here.".to_owned())
    } else {
        Some("Only approved refunds can have a payout prepared here.".to_owned())
    }
}

pub fn refund_account_label(account: &RefundAccountRef) -> String {
    let code = account.code.trim();
    let name = account.name.trim();
    if !code.is_empty() && !name.is_empty() {
        format!("{code} · {name}")
    } else if !code.is_empty() {
        code.to_owned()
    } else if !name.is_empty() {
        name.to_owned()
    } else {
        account.id.clone()
    }
}

pub fn refund_fx_gain_candidates(context: &RefundPayoutContext) -> Vec<&RefundAccountRef> {
    context
        .fx_accounts
        .iter()
        .filter(|account| account.category.as_deref() != Some("other_expense"))
        .collect()
}

pub fn refund_fx_loss_candidates(context: &RefundPayoutContext) -> Vec<&RefundAccountRef> {
    context
        .fx_accounts
        .iter()
        .filter(|account| account.category.as_deref() != Some("other_income"))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundPrepareDraft {
    pub refund_id: String,
    pub expected_version: i64,
    pub amount_minor: i64,
    pub planned_date: String,
    pub cash_account_id: String,
    pub fx_gain_account_id: Option<String>,
    pub fx_loss_account_id: Option<String>,
    pub currency: String,
    pub number: String,
    pub return_date: Option<String>,
}

pub fn build_refund_prepare(
    detail: &RefundDetail,
    context: &RefundPayoutContext,
    amount_text: &str,
    planned_date: &str,
    cash_account_id: &str,
    fx_gain_account_id: &str,
    fx_loss_account_id: &str,
) -> Result<RefundPrepareDraft, String> {
    if !can_prepare_refund(detail) {
        return Err(refund_prepare_note(detail)
            .unwrap_or_else(|| "Refresh the refund, then prepare the payout again.".to_owned()));
    }
    let version = refund_prepare_basis(detail)
        .ok_or_else(|| "Refresh the refund, then prepare the payout again.".to_owned())?;
    if context.refund_id != detail.refund.id
        || context.status != "approved"
        || context.version != version
        || !context.can_pay
        || context.outstanding_minor != detail.refund.outstanding_minor
        || !context.currency.eq_ignore_ascii_case(&detail.refund.currency)
    {
        return Err(
            "The refund changed since it was loaded. Refresh the refund, then prepare the payout again."
                .to_owned(),
        );
    }
    let amount_minor = parse_minor(amount_text)
        .ok_or_else(|| "Enter the payout amount with at most two decimal places.".to_owned())?;
    if amount_minor <= 0 {
        return Err("Enter a positive payout amount.".to_owned());
    }
    if amount_minor > detail.refund.outstanding_minor {
        return Err(format!(
            "The payout cannot exceed the outstanding amount {}.",
            money(detail.refund.outstanding_minor, &detail.refund.currency)
        ));
    }
    let date = planned_date.trim();
    if !valid_date(date) {
        return Err("Use a valid planned date (YYYY-MM-DD).".to_owned());
    }
    if let Some(return_date) = &context.return_date {
        if date < return_date.as_str() {
            return Err(format!(
                "Choose a planned date on or after the return date ({return_date})."
            ));
        }
    }
    let cash = cash_account_id.trim();
    if cash.is_empty() || !context.accounts.iter().any(|account| account.id == cash) {
        return Err("Choose the cash account for this payout.".to_owned());
    }
    let gain = fx_gain_account_id.trim();
    if !gain.is_empty()
        && !refund_fx_gain_candidates(context)
            .iter()
            .any(|account| account.id == gain)
    {
        return Err("Choose an FX gain account from the list, or leave it empty.".to_owned());
    }
    let loss = fx_loss_account_id.trim();
    if !loss.is_empty()
        && !refund_fx_loss_candidates(context)
            .iter()
            .any(|account| account.id == loss)
    {
        return Err("Choose an FX loss account from the list, or leave it empty.".to_owned());
    }
    let input = RefundInstructionInput {
        expected_version: version,
        amount: minor_text(amount_minor),
        planned_date: date.to_owned(),
        cash_account_id: cash.to_owned(),
        fx_gain_account_id: if gain.is_empty() {
            None
        } else {
            Some(gain.to_owned())
        },
        fx_loss_account_id: if loss.is_empty() {
            None
        } else {
            Some(loss.to_owned())
        },
    };
    validate_refund_instruction(&input)?;
    Ok(RefundPrepareDraft {
        refund_id: detail.refund.id.clone(),
        expected_version: version,
        amount_minor,
        planned_date: date.to_owned(),
        cash_account_id: cash.to_owned(),
        fx_gain_account_id: input.fx_gain_account_id,
        fx_loss_account_id: input.fx_loss_account_id,
        currency: detail.refund.currency.clone(),
        number: detail.refund.number.clone(),
        return_date: context.return_date.clone(),
    })
}

fn refund_instruction_input(draft: &RefundPrepareDraft) -> RefundInstructionInput {
    RefundInstructionInput {
        expected_version: draft.expected_version,
        amount: minor_text(draft.amount_minor),
        planned_date: draft.planned_date.clone(),
        cash_account_id: draft.cash_account_id.clone(),
        fx_gain_account_id: draft.fx_gain_account_id.clone(),
        fx_loss_account_id: draft.fx_loss_account_id.clone(),
    }
}

pub fn refund_prepare_notice(
    prepared: &PreparedRefundInstruction,
    draft: &RefundPrepareDraft,
) -> String {
    format!(
        "Payout for refund {} prepared — server confirms status {} (version {}), amount {}.",
        draft.number,
        prepared.status,
        prepared.version,
        money(draft.amount_minor, &draft.currency)
    )
}

pub fn confirm_refund_prepare(
    prepared: &PreparedRefundInstruction,
    draft: &RefundPrepareDraft,
    found: &RefundDetail,
) -> Result<(), String> {
    if prepared.obligation_id != draft.refund_id {
        return Err(
            "Confirmation mismatch: the prepared instruction is for a different refund.".into(),
        );
    }
    if prepared.status != "prepared" || prepared.version != 1 {
        return Err("Confirmation mismatch: the prepared instruction is not in prepared state.".into());
    }
    if found.refund.id != draft.refund_id {
        return Err("Confirmation mismatch: the refund record is a different refund.".into());
    }
    let instruction = found
        .instructions
        .iter()
        .find(|item| item.id == prepared.id)
        .ok_or("Confirmation mismatch: the prepared instruction is not on the refund record.")?;
    if instruction.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the instruction amount differs.".into());
    }
    if instruction.planned_date != draft.planned_date {
        return Err("Confirmation mismatch: the instruction planned date differs.".into());
    }
    if instruction.bank_account != draft.cash_account_id {
        return Err("Confirmation mismatch: the instruction cash account differs.".into());
    }
    if instruction.status != prepared.status || instruction.version != prepared.version {
        return Err("Confirmation mismatch: the instruction state differs.".into());
    }
    Ok(())
}

pub fn payment_row(payment: &Payment) -> Row {
    let title = if payment.number.trim().is_empty() {
        payment.id.clone()
    } else {
        payment.number.clone()
    };
    Row {
        id: payment.id.clone(),
        title,
        sub: join_bits(&[&payment.counterparty, &payment.kind, &payment.status]),
        amount: money(payment.amount_minor, &payment.currency),
    }
}

pub fn payment_rows(page: &PaymentPage) -> Vec<Row> {
    page.items.iter().map(payment_row).collect()
}

pub fn mapping_count(workspace: &BookWorkspace, rule_id: &str) -> usize {
    workspace
        .mappings
        .iter()
        .filter(|mapping| mapping.rule_id == rule_id)
        .count()
}

pub fn mappings_for<'a>(workspace: &'a BookWorkspace, rule_id: &str) -> Vec<&'a BookMapping> {
    workspace
        .mappings
        .iter()
        .filter(|mapping| mapping.rule_id == rule_id)
        .collect()
}

pub fn book_rule_row(workspace: &BookWorkspace, rule: &BookRule) -> Row {
    let count = mapping_count(workspace, &rule.id);
    Row {
        id: rule.id.clone(),
        title: format!("{} → {}", rule.primary_name, rule.secondary_name),
        sub: join_bits(&[&rule.effective_date, &rule.status]),
        amount: if count == 1 {
            "1 mapping".to_owned()
        } else {
            format!("{count} mappings")
        },
    }
}

pub fn book_rows(workspace: &BookWorkspace) -> Vec<Row> {
    workspace
        .rules
        .iter()
        .map(|rule| book_rule_row(workspace, rule))
        .collect()
}

pub fn book_account_label(workspace: &BookWorkspace, account_id: &str) -> String {
    match workspace
        .accounts
        .iter()
        .find(|account| account.id == account_id)
    {
        Some(account) => join_bits(&[&account.code, &account.name]),
        None => account_id.to_owned(),
    }
}

pub fn book_summary(workspace: &BookWorkspace) -> String {
    join_bits(&[
        &format!("{} charts", workspace.charts.len()),
        &format!("{} accounts", workspace.accounts.len()),
        &format!("{} open periods", workspace.periods.len()),
        &format!("{} dimensions", workspace.definitions.len()),
        &format!("{} dimension values", workspace.values.len()),
    ])
}

pub fn book_decide_basis(rule: &BookRule) -> Option<i64> {
    if rule.status != "draft" {
        return None;
    }
    let version = rule.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_decide_book(rule: &BookRule, access: &Access) -> bool {
    book_decide_basis(rule).is_some() && access.can_approve()
}

pub fn book_decide_note(rule: &BookRule, access: &Access) -> Option<String> {
    if can_decide_book(rule, access) {
        None
    } else if rule.status == "approved" {
        Some("This book rule is already approved and active.".to_owned())
    } else if rule.status == "rejected" {
        Some("This book rule was rejected.".to_owned())
    } else if rule.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this book rule but cannot decide it. Deciding needs the finance.approve permission."
                .to_owned(),
        )
    } else if rule.status == "draft" {
        Some("Only a draft book rule with a recorded version can be decided here.".to_owned())
    } else {
        Some("Only draft book rules can be approved or rejected here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookDecisionDraft {
    pub rule_id: String,
    pub expected_version: i64,
    pub approve: bool,
    pub reason: String,
    pub primary_name: String,
    pub secondary_name: String,
}

pub fn build_book_decision(
    rule: &BookRule,
    access: &Access,
    approve: bool,
    reason: &str,
) -> Result<BookDecisionDraft, String> {
    if !can_decide_book(rule, access) {
        return Err(book_decide_note(rule, access)
            .unwrap_or_else(|| "Refresh the book rule, then decide it again.".to_owned()));
    }
    let version = book_decide_basis(rule)
        .ok_or_else(|| "Refresh the book rule, then decide it again.".to_owned())?;
    validate_book_decision(version, reason)?;
    Ok(BookDecisionDraft {
        rule_id: rule.id.clone(),
        expected_version: version,
        approve,
        reason: reason.trim().to_owned(),
        primary_name: rule.primary_name.clone(),
        secondary_name: rule.secondary_name.clone(),
    })
}

pub fn book_decision_notice(decided: &DecidedBookRule, draft: &BookDecisionDraft) -> String {
    format!(
        "Book rule {} → {} {} — server confirms status {} (version {}).",
        draft.primary_name,
        draft.secondary_name,
        if draft.approve {
            "approved"
        } else {
            "rejected"
        },
        decided.status,
        decided.version
    )
}

pub fn confirm_book_decision(
    decided: &DecidedBookRule,
    draft: &BookDecisionDraft,
    found: &BookWorkspace,
) -> Result<(), String> {
    if decided.id != draft.rule_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different book rule.".into(),
        );
    }
    let Some(rule) = found.rules.iter().find(|item| item.id == draft.rule_id) else {
        return Err("Confirmation mismatch: the book rule was not found on re-read.".into());
    };
    if rule.status != decided.status {
        return Err("Confirmation mismatch: the book rule status differs.".into());
    }
    if rule.version != decided.version {
        return Err("Confirmation mismatch: the book rule version differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookPrepareDraft {
    pub input: BookRulePrepareInput,
    pub primary_name: String,
    pub secondary_name: String,
}

pub fn book_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view books but cannot create a book rule. Creating needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn build_book_prepare(
    workspace: &BookWorkspace,
    primary_chart_id: &str,
    secondary_chart_id: &str,
    effective_date: &str,
    opening_period_id: &str,
    reason: &str,
    mappings: &[(String, String)],
) -> Result<BookPrepareDraft, String> {
    if let Some(note) = book_write_note(&workspace.access) {
        return Err(note);
    }
    let primary = workspace
        .charts
        .iter()
        .find(|chart| chart.id == primary_chart_id)
        .ok_or_else(|| "Choose the primary book from the listed charts.".to_owned())?;
    let secondary = workspace
        .charts
        .iter()
        .find(|chart| chart.id == secondary_chart_id)
        .ok_or_else(|| "Choose the secondary book from the listed charts.".to_owned())?;
    if primary.id == secondary.id {
        return Err("Choose two different charts for the primary and secondary books.".to_owned());
    }
    if !workspace
        .periods
        .iter()
        .any(|period| period.id == opening_period_id)
    {
        return Err("Choose the opening period from the listed periods.".to_owned());
    }
    for (primary_account, secondary_account) in mappings {
        if !workspace
            .accounts
            .iter()
            .any(|account| &account.id == primary_account && account.chart_id == primary.id)
        {
            return Err("Each primary account must belong to the primary chart.".to_owned());
        }
        if !workspace
            .accounts
            .iter()
            .any(|account| &account.id == secondary_account && account.chart_id == secondary.id)
        {
            return Err("Each secondary account must belong to the secondary chart.".to_owned());
        }
    }
    let input = BookRulePrepareInput {
        primary_chart_id: primary.id.clone(),
        secondary_chart_id: secondary.id.clone(),
        effective_date: effective_date.trim().to_owned(),
        opening_period_id: opening_period_id.to_owned(),
        reason: reason.trim().to_owned(),
        mappings: mappings
            .iter()
            .map(
                |(primary_account_id, secondary_account_id)| BookRuleMappingInput {
                    primary_account_id: primary_account_id.clone(),
                    secondary_account_id: secondary_account_id.clone(),
                },
            )
            .collect(),
    };
    validate_book_prepare(&input)?;
    Ok(BookPrepareDraft {
        input,
        primary_name: primary.name.clone(),
        secondary_name: secondary.name.clone(),
    })
}

pub fn book_prepare_notice(prepared: &PreparedBookRule, draft: &BookPrepareDraft) -> String {
    format!(
        "Book rule {} → {} prepared — server confirms status {} (version {}), {} opening rows.",
        draft.primary_name,
        draft.secondary_name,
        prepared.status,
        prepared.version,
        prepared.opening.len()
    )
}

pub fn confirm_book_prepare(
    prepared: &PreparedBookRule,
    draft: &BookPrepareDraft,
    found: &BookWorkspace,
) -> Result<(), String> {
    let Some(rule) = found.rules.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the book rule was not found on re-read.".into());
    };
    if rule.status != prepared.status {
        return Err("Confirmation mismatch: the book rule status differs.".into());
    }
    if rule.version != prepared.version {
        return Err("Confirmation mismatch: the book rule version differs.".into());
    }
    if rule.primary_chart_id != draft.input.primary_chart_id
        || rule.secondary_chart_id != draft.input.secondary_chart_id
    {
        return Err("Confirmation mismatch: the book rule charts differ.".into());
    }
    if rule.effective_date != draft.input.effective_date {
        return Err("Confirmation mismatch: the book rule effective date differs.".into());
    }
    if mapping_count(found, &prepared.id) != draft.input.mappings.len() {
        return Err("Confirmation mismatch: the book rule mapping count differs.".into());
    }
    Ok(())
}

pub fn dimension_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view books but cannot create a dimension. Creating needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn can_create_dimension(access: &Access) -> bool {
    access.can_write()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DimensionValueForm {
    pub code: String,
    pub name: String,
}

impl DimensionValueForm {
    pub fn blank() -> Self {
        Self::default()
    }
}

pub fn build_dimension(
    access: &Access,
    code: &str,
    name: &str,
    required: bool,
    values: &[DimensionValueForm],
) -> Result<DimensionCreateInput, String> {
    if let Some(note) = dimension_write_note(access) {
        return Err(note);
    }
    let input = DimensionCreateInput {
        code: code.to_owned(),
        name: name.trim().to_owned(),
        required,
        values: values
            .iter()
            .map(|value| DimensionValueInput {
                code: value.code.trim().to_owned(),
                name: value.name.trim().to_owned(),
            })
            .collect(),
    };
    validate_dimension(&input)?;
    Ok(input)
}

pub fn dimension_rows(workspace: &BookWorkspace) -> Vec<Row> {
    workspace
        .definitions
        .iter()
        .map(|definition| Row {
            id: definition.id.clone(),
            title: definition.name.clone(),
            sub: join_bits(&[
                &definition.code,
                if definition.required {
                    "required"
                } else {
                    "optional"
                },
                &definition.status,
            ]),
            amount: format!(
                "{} values",
                workspace
                    .values
                    .iter()
                    .filter(|value| value.dimension_id == definition.id)
                    .count()
            ),
        })
        .collect()
}

pub fn dimension_create_notice(created: &CreatedDimension, input: &DimensionCreateInput) -> String {
    format!(
        "Dimension {} ({}) created — server confirms status {} (version {}), {} values.",
        input.name,
        input.code,
        created.status,
        created.version,
        input.values.len()
    )
}

pub fn confirm_dimension_create(
    created: &CreatedDimension,
    input: &DimensionCreateInput,
    found: &BookWorkspace,
) -> Result<(), String> {
    let Some(definition) = found.definitions.iter().find(|item| item.id == created.id) else {
        return Err("Confirmation mismatch: the dimension was not found on re-read.".into());
    };
    if definition.code != input.code {
        return Err("Confirmation mismatch: the dimension code differs.".into());
    }
    if definition.name != input.name {
        return Err("Confirmation mismatch: the dimension name differs.".into());
    }
    if definition.required != input.required {
        return Err("Confirmation mismatch: the dimension requirement differs.".into());
    }
    if definition.status != created.status {
        return Err("Confirmation mismatch: the dimension status differs.".into());
    }
    if definition.version != created.version {
        return Err("Confirmation mismatch: the dimension version differs.".into());
    }
    let mut want: Vec<(&str, &str)> = input
        .values
        .iter()
        .map(|value| (value.code.as_str(), value.name.as_str()))
        .collect();
    let mut got: Vec<(&str, &str)> = found
        .values
        .iter()
        .filter(|value| value.dimension_id == created.id)
        .map(|value| (value.code.as_str(), value.name.as_str()))
        .collect();
    want.sort_unstable();
    got.sort_unstable();
    if want != got {
        return Err("Confirmation mismatch: the dimension values differ.".into());
    }
    Ok(())
}

pub const DUE_KINDS: [(&str, &str); 4] = [
    ("billing", "Billing"),
    ("recognition", "Recognition"),
    ("asset_depreciation", "Asset depreciation"),
    ("instrument_payment", "Instrument payment"),
];

pub fn due_kind_label(kind: &str) -> String {
    DUE_KINDS
        .iter()
        .find(|(value, _)| *value == kind)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

pub fn due_row(draft: &DueDraft) -> Row {
    Row {
        id: draft.id.clone(),
        title: due_kind_label(&draft.kind),
        sub: join_bits(&[&draft.run_on, &draft.status]),
        amount: draft.source_id.clone(),
    }
}

pub fn due_rows(page: &DueDraftPage) -> Vec<Row> {
    page.items.iter().map(due_row).collect()
}

pub fn due_summary(page: &DueDraftPage) -> String {
    join_bits(&[
        &format!("{} due drafts", page.items.len()),
        &format!(
            "{} scheduled",
            page.items
                .iter()
                .filter(|item| item.status == "scheduled")
                .count()
        ),
        &format!(
            "{} blocked",
            page.items
                .iter()
                .filter(|item| item.status == "blocked")
                .count()
        ),
    ])
}

pub fn due_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view due drafts but cannot schedule or decide them. Scheduling needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn due_decide_basis(draft: &DueDraft) -> Option<i64> {
    if !matches!(draft.status.as_str(), "scheduled" | "blocked") {
        return None;
    }
    let version = draft.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_decide_due(draft: &DueDraft, access: &Access) -> bool {
    due_decide_basis(draft).is_some() && access.can_write()
}

pub fn due_decide_note(draft: &DueDraft, access: &Access) -> Option<String> {
    if can_decide_due(draft, access) {
        None
    } else if draft.status == "cancelled" {
        Some("This due draft was cancelled and is closed.".to_owned())
    } else if matches!(draft.status.as_str(), "scheduled" | "blocked") && !access.can_write() {
        Some(
            "Your role can view this due draft but cannot decide it. Deciding needs the finance.write permission."
                .to_owned(),
        )
    } else if matches!(draft.status.as_str(), "scheduled" | "blocked") {
        Some(
            "Only a scheduled or blocked due draft with a recorded version can be decided here."
                .to_owned(),
        )
    } else {
        Some("Only scheduled or blocked due drafts can be retried or cancelled here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueDecisionDraft {
    pub draft_id: String,
    pub expected_version: i64,
    pub retry: bool,
    pub reason: String,
    pub kind_label: String,
    pub run_on: String,
}

pub fn build_due_decision(
    draft: &DueDraft,
    access: &Access,
    retry: bool,
    reason: &str,
) -> Result<DueDecisionDraft, String> {
    if !can_decide_due(draft, access) {
        return Err(due_decide_note(draft, access)
            .unwrap_or_else(|| "Refresh the due draft, then decide it again.".to_owned()));
    }
    let version = due_decide_basis(draft)
        .ok_or_else(|| "Refresh the due draft, then decide it again.".to_owned())?;
    validate_due_decision(version, reason)?;
    Ok(DueDecisionDraft {
        draft_id: draft.id.clone(),
        expected_version: version,
        retry,
        reason: reason.trim().to_owned(),
        kind_label: due_kind_label(&draft.kind),
        run_on: draft.run_on.clone(),
    })
}

pub fn due_decision_notice(decided: &DecidedDueDraft, draft: &DueDecisionDraft) -> String {
    format!(
        "Due draft {} (run {}) {} — server confirms status {} (version {}).",
        draft.kind_label,
        draft.run_on,
        if draft.retry { "retried" } else { "cancelled" },
        decided.status,
        decided.version
    )
}

pub fn confirm_due_decision(
    decided: &DecidedDueDraft,
    draft: &DueDecisionDraft,
    found: &DueDraftPage,
) -> Result<(), String> {
    if decided.id != draft.draft_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different due draft.".into(),
        );
    }
    let Some(item) = found.items.iter().find(|item| item.id == draft.draft_id) else {
        return Err("Confirmation mismatch: the due draft was not found on re-read.".into());
    };
    if item.status != decided.status {
        return Err("Confirmation mismatch: the due draft status differs.".into());
    }
    if item.version != decided.version {
        return Err("Confirmation mismatch: the due draft version differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueScheduleDraft {
    pub input: DueDraftScheduleInput,
    pub kind_label: String,
}

pub fn build_due_schedule(
    access: &Access,
    kind: &str,
    source_id: &str,
    run_on: &str,
    input_json: &str,
    reason: &str,
) -> Result<DueScheduleDraft, String> {
    if let Some(note) = due_write_note(access) {
        return Err(note);
    }
    let input = DueDraftScheduleInput {
        kind: kind.to_owned(),
        source_id: source_id.trim().to_owned(),
        run_on: run_on.to_owned(),
        input_json: input_json.to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_due_schedule(&input)?;
    Ok(DueScheduleDraft {
        kind_label: due_kind_label(&input.kind),
        input,
    })
}

pub fn due_schedule_notice(scheduled: &ScheduledDueDraft, draft: &DueScheduleDraft) -> String {
    format!(
        "Due draft scheduled — server confirms status {} (version {}), id {}.",
        scheduled.status, scheduled.version, scheduled.id
    )
}

pub fn confirm_due_schedule(
    scheduled: &ScheduledDueDraft,
    draft: &DueScheduleDraft,
    found: &DueDraftPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == scheduled.id) else {
        return Err("Confirmation mismatch: the due draft was not found on re-read.".into());
    };
    if item.status != scheduled.status {
        return Err("Confirmation mismatch: the due draft status differs.".into());
    }
    if item.version != scheduled.version {
        return Err("Confirmation mismatch: the due draft version differs.".into());
    }
    if item.kind != draft.input.kind
        || item.source_id != draft.input.source_id
        || item.run_on != draft.input.run_on
    {
        return Err("Confirmation mismatch: the due draft source or run date differs.".into());
    }
    Ok(())
}

pub fn adjustment_row(adjustment: &BookAdjustment) -> Row {
    Row {
        id: adjustment.id.clone(),
        title: adjustment.primary_journal_id.clone(),
        sub: join_bits(&[&adjustment.chart_id, &adjustment.status]),
        amount: format!("v{}", adjustment.version),
    }
}

pub fn adjustment_rows(page: &BookAdjustmentPage) -> Vec<Row> {
    page.items.iter().map(adjustment_row).collect()
}

pub fn adjustment_summary(page: &BookAdjustmentPage) -> String {
    join_bits(&[
        &format!("{} book adjustments", page.items.len()),
        &format!(
            "{} draft",
            page.items
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} posted",
            page.items
                .iter()
                .filter(|item| item.status == "posted")
                .count()
        ),
    ])
}

pub fn adjustment_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view book adjustments but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn adjustment_decide_basis(adjustment: &BookAdjustment) -> Option<i64> {
    if adjustment.status != "draft" {
        return None;
    }
    let version = adjustment.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_decide_adjustment(adjustment: &BookAdjustment, access: &Access) -> bool {
    adjustment_decide_basis(adjustment).is_some() && access.can_approve()
}

pub fn adjustment_decide_note(adjustment: &BookAdjustment, access: &Access) -> Option<String> {
    if can_decide_adjustment(adjustment, access) {
        None
    } else if adjustment.status == "posted" {
        Some("This book adjustment is posted. It can be reversed, not decided again.".to_owned())
    } else if adjustment.status == "rejected" {
        Some("This book adjustment was rejected and is closed.".to_owned())
    } else if adjustment.status == "reversed" {
        Some("This book adjustment was reversed and is closed.".to_owned())
    } else if adjustment.status == "draft" && !access.can_approve() {
        Some(
            "Your role can view this book adjustment but cannot decide it. Deciding needs the finance.approve permission."
                .to_owned(),
        )
    } else if adjustment.status == "draft" {
        Some("Only a draft book adjustment with a recorded version can be decided here.".to_owned())
    } else {
        Some("Only draft book adjustments can be posted or rejected here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentDecisionDraft {
    pub adjustment_id: String,
    pub expected_version: i64,
    pub post: bool,
    pub reason: String,
    pub primary_journal_id: String,
}

pub fn build_adjustment_decision(
    adjustment: &BookAdjustment,
    access: &Access,
    post: bool,
    reason: &str,
) -> Result<AdjustmentDecisionDraft, String> {
    if !can_decide_adjustment(adjustment, access) {
        return Err(adjustment_decide_note(adjustment, access)
            .unwrap_or_else(|| "Refresh the book adjustment, then decide it again.".to_owned()));
    }
    let version = adjustment_decide_basis(adjustment)
        .ok_or_else(|| "Refresh the book adjustment, then decide it again.".to_owned())?;
    validate_adjustment_decision(version, reason)?;
    Ok(AdjustmentDecisionDraft {
        adjustment_id: adjustment.id.clone(),
        expected_version: version,
        post,
        reason: reason.trim().to_owned(),
        primary_journal_id: adjustment.primary_journal_id.clone(),
    })
}

pub fn adjustment_decision_notice(
    decided: &DecidedBookAdjustment,
    draft: &AdjustmentDecisionDraft,
) -> String {
    format!(
        "Book adjustment for {} {} — server confirms status {} (version {}).",
        draft.primary_journal_id,
        if draft.post { "posted" } else { "rejected" },
        decided.status,
        decided.version
    )
}

pub fn confirm_adjustment_decision(
    decided: &DecidedBookAdjustment,
    draft: &AdjustmentDecisionDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    if decided.id != draft.adjustment_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different book adjustment."
                .into(),
        );
    }
    let Some(item) = found
        .items
        .iter()
        .find(|item| item.id == draft.adjustment_id)
    else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != decided.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != decided.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.journal_id != decided.journal_id {
        return Err("Confirmation mismatch: the book adjustment journal differs.".into());
    }
    Ok(())
}

pub fn adjustment_reverse_basis(adjustment: &BookAdjustment) -> Option<i64> {
    if adjustment.status != "posted" {
        return None;
    }
    let version = adjustment.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_reverse_adjustment(adjustment: &BookAdjustment, access: &Access) -> bool {
    adjustment_reverse_basis(adjustment).is_some() && access.can_approve()
}

pub fn adjustment_reverse_note(adjustment: &BookAdjustment, access: &Access) -> Option<String> {
    if can_reverse_adjustment(adjustment, access) {
        None
    } else if adjustment.status == "draft" {
        Some("This book adjustment is still a draft. Post it before reversing it.".to_owned())
    } else if adjustment.status == "rejected" {
        Some("This book adjustment was rejected and cannot be reversed.".to_owned())
    } else if adjustment.status == "reversed" {
        Some("This book adjustment was already reversed and is closed.".to_owned())
    } else if adjustment.status == "posted" && !access.can_approve() {
        Some(
            "Your role can view this book adjustment but cannot reverse it. Reversing needs the finance.approve permission."
                .to_owned(),
        )
    } else if adjustment.status == "posted" {
        Some(
            "Only a posted book adjustment with a recorded version can be reversed here."
                .to_owned(),
        )
    } else {
        Some("Only posted book adjustments can be reversed here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentReverseDraft {
    pub adjustment_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
    pub primary_journal_id: String,
}

pub fn build_adjustment_reverse(
    adjustment: &BookAdjustment,
    access: &Access,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<AdjustmentReverseDraft, String> {
    if !can_reverse_adjustment(adjustment, access) {
        return Err(adjustment_reverse_note(adjustment, access)
            .unwrap_or_else(|| "Refresh the book adjustment, then reverse it again.".to_owned()));
    }
    let version = adjustment_reverse_basis(adjustment)
        .ok_or_else(|| "Refresh the book adjustment, then reverse it again.".to_owned())?;
    validate_adjustment_reverse(version, reason, period_id, entry_date)?;
    Ok(AdjustmentReverseDraft {
        adjustment_id: adjustment.id.clone(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        primary_journal_id: adjustment.primary_journal_id.clone(),
    })
}

pub fn adjustment_reverse_notice(
    reversed: &ReversedBookAdjustment,
    draft: &AdjustmentReverseDraft,
) -> String {
    format!(
        "Book adjustment for {} reversed — server confirms status {} (version {}), reversal journal {}.",
        draft.primary_journal_id, reversed.status, reversed.version, reversed.reversal_journal_id
    )
}

pub fn confirm_adjustment_reverse(
    reversed: &ReversedBookAdjustment,
    draft: &AdjustmentReverseDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    if reversed.id != draft.adjustment_id {
        return Err(
            "Confirmation mismatch: the confirmed reversal is for a different book adjustment."
                .into(),
        );
    }
    let Some(item) = found
        .items
        .iter()
        .find(|item| item.id == draft.adjustment_id)
    else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != reversed.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != reversed.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.reversal_journal_id.as_deref() != Some(reversed.reversal_journal_id.as_str()) {
        return Err("Confirmation mismatch: the book adjustment reversal journal differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdjustmentPrepareDraft {
    pub input: BookAdjustmentPrepareInput,
}

pub fn build_adjustment_prepare(
    access: &Access,
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    primary_journal_id: &str,
    reason: &str,
    lines: &[LineForm],
) -> Result<AdjustmentPrepareDraft, String> {
    if let Some(note) = adjustment_write_note(access) {
        return Err(note);
    }
    if chart_id.trim().is_empty() {
        return Err("Choose a chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose a period.".into());
    }
    if primary_journal_id.trim().is_empty() {
        return Err("Choose the primary journal to adjust.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Use a valid entry date (YYYY-MM-DD).".into());
    }
    if !(2..=500).contains(&lines.len()) {
        return Err("A book adjustment needs at least two lines.".into());
    }
    let mut draft_lines = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if line.account_id.trim().is_empty() {
            return Err(format!("Line {}: choose an account.", index + 1));
        }
        if line.description.chars().count() > 500 {
            return Err(format!("Line {}: description is too long.", index + 1));
        }
        let debit = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit).ok_or_else(|| {
                format!(
                    "Line {}: debit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        let credit = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit).ok_or_else(|| {
                format!(
                    "Line {}: credit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        if (debit > 0) == (credit > 0) {
            return Err(format!(
                "Line {}: enter exactly one of debit or credit.",
                index + 1
            ));
        }
        let description = line.description.trim().to_owned();
        draft_lines.push(BookAdjustmentLineInput {
            account_id: line.account_id.trim().to_owned(),
            description: if description.is_empty() {
                None
            } else {
                Some(description)
            },
            debit_minor: debit,
            credit_minor: credit,
        });
    }
    let input = BookAdjustmentPrepareInput {
        chart_id: chart_id.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        lines: draft_lines,
        primary_journal_id: primary_journal_id.trim().to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_book_adjustment_prepare(&input)?;
    Ok(AdjustmentPrepareDraft { input })
}

pub fn adjustment_prepare_notice(
    prepared: &PreparedBookAdjustment,
    draft: &AdjustmentPrepareDraft,
) -> String {
    format!(
        "Book adjustment for {} prepared — server confirms status {} (version {}), {} lines.",
        draft.input.primary_journal_id,
        prepared.status,
        prepared.version,
        draft.input.lines.len()
    )
}

pub fn confirm_adjustment_prepare(
    prepared: &PreparedBookAdjustment,
    draft: &AdjustmentPrepareDraft,
    found: &BookAdjustmentPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the book adjustment was not found on re-read.".into());
    };
    if item.status != prepared.status {
        return Err("Confirmation mismatch: the book adjustment status differs.".into());
    }
    if item.version != prepared.version {
        return Err("Confirmation mismatch: the book adjustment version differs.".into());
    }
    if item.chart_id != draft.input.chart_id
        || item.primary_journal_id != draft.input.primary_journal_id
        || item.source_hash != prepared.source_hash
    {
        return Err("Confirmation mismatch: the book adjustment source differs.".into());
    }
    Ok(())
}

pub const ACCRUAL_FREQUENCIES: [(&str, &str); 3] = [
    ("monthly", "Monthly"),
    ("quarterly", "Quarterly"),
    ("annual", "Annual"),
];

pub fn accrual_frequency_label(frequency: &str) -> String {
    ACCRUAL_FREQUENCIES
        .iter()
        .find(|(value, _)| *value == frequency)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| frequency.to_owned())
}

pub fn accrual_row(schedule: &AccrualSchedule) -> Row {
    Row {
        id: schedule.id.clone(),
        title: schedule.description.clone(),
        sub: join_bits(&[
            &schedule.status,
            &accrual_frequency_label(&schedule.frequency),
            &schedule.start_date,
        ]),
        amount: money(schedule.total_minor, &schedule.currency),
    }
}

pub fn accrual_rows(workspace: &AccrualWorkspace) -> Vec<Row> {
    workspace.schedules.iter().map(accrual_row).collect()
}

pub fn accrual_runs_for<'a>(
    workspace: &'a AccrualWorkspace,
    schedule_id: &str,
) -> Vec<&'a AccrualRun> {
    workspace
        .runs
        .iter()
        .filter(|run| run.schedule_id == schedule_id)
        .collect()
}

pub fn accrual_summary(workspace: &AccrualWorkspace) -> String {
    join_bits(&[
        &format!("{} schedules", workspace.schedules.len()),
        &format!(
            "{} draft",
            workspace
                .schedules
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} active",
            workspace
                .schedules
                .iter()
                .filter(|item| item.status == "active")
                .count()
        ),
        &format!("{} runs", workspace.runs.len()),
        &format!(
            "{} prepared",
            workspace
                .runs
                .iter()
                .filter(|item| item.status == "prepared")
                .count()
        ),
    ])
}

pub fn accrual_account_label(workspace: &AccrualWorkspace, account_id: &str) -> String {
    workspace
        .accounts
        .iter()
        .find(|account| account.id == account_id)
        .map(|account| join_bits(&[&account.code, &account.name]))
        .unwrap_or_else(|| account_id.to_owned())
}

pub fn accrual_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view accrual schedules but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn accrual_same_user(current: Option<&str>, who: &str) -> bool {
    matches!(current, Some(user) if !user.is_empty() && !who.trim().is_empty() && user == who)
}

fn accrual_different_user(current: Option<&str>, who: &str) -> bool {
    matches!(current, Some(user) if !user.trim().is_empty() && !who.trim().is_empty() && user != who)
}

fn accrual_version(version: i64) -> Option<i64> {
    if (1..=9_007_199_254_740_990).contains(&version) {
        Some(version)
    } else {
        None
    }
}

pub fn accrual_approve_basis(
    schedule: &AccrualSchedule,
    current_user_id: Option<&str>,
) -> Option<i64> {
    if schedule.status != "draft" {
        return None;
    }
    if !accrual_different_user(current_user_id, &schedule.created_by) {
        return None;
    }
    accrual_version(schedule.version)
}

pub fn can_approve_accrual(schedule: &AccrualSchedule, workspace: &AccrualWorkspace) -> bool {
    accrual_approve_basis(schedule, workspace.current_user_id.as_deref()).is_some()
        && workspace.access.can_approve()
}

pub fn accrual_approve_note(
    schedule: &AccrualSchedule,
    workspace: &AccrualWorkspace,
) -> Option<String> {
    if can_approve_accrual(schedule, workspace) {
        None
    } else if schedule.status == "active" {
        Some("This accrual schedule is already active.".to_owned())
    } else if schedule.status == "cancelled" {
        Some("This accrual schedule was cancelled and is closed.".to_owned())
    } else if schedule.status == "completed" {
        Some("This accrual schedule is completed and is closed.".to_owned())
    } else if schedule.status == "draft"
        && accrual_same_user(workspace.current_user_id.as_deref(), &schedule.created_by)
    {
        Some(
            "Only a reviewer other than the schedule creator can approve this schedule. The server refuses self-approval."
                .to_owned(),
        )
    } else if schedule.status == "draft" && !workspace.access.can_approve() {
        Some(
            "Your role can view this accrual schedule but cannot approve it. Approving needs the finance.approve permission."
                .to_owned(),
        )
    } else if schedule.status == "draft" {
        Some(
            "Only a draft accrual schedule with a recorded version can be approved here."
                .to_owned(),
        )
    } else {
        Some("Only draft accrual schedules can be approved here.".to_owned())
    }
}

pub fn accrual_cancel_basis(schedule: &AccrualSchedule) -> Option<i64> {
    if !matches!(schedule.status.as_str(), "draft" | "active") {
        return None;
    }
    accrual_version(schedule.version)
}

pub fn can_cancel_accrual(schedule: &AccrualSchedule, workspace: &AccrualWorkspace) -> bool {
    accrual_cancel_basis(schedule).is_some() && workspace.access.can_write()
}

pub fn accrual_cancel_note(
    schedule: &AccrualSchedule,
    workspace: &AccrualWorkspace,
) -> Option<String> {
    if can_cancel_accrual(schedule, workspace) {
        None
    } else if schedule.status == "cancelled" {
        Some("This accrual schedule was already cancelled.".to_owned())
    } else if schedule.status == "completed" {
        Some("This accrual schedule is completed and cannot be cancelled.".to_owned())
    } else if matches!(schedule.status.as_str(), "draft" | "active")
        && !workspace.access.can_write()
    {
        Some(
            "Your role can view this accrual schedule but cannot cancel it. Cancelling needs the finance.write permission."
                .to_owned(),
        )
    } else if matches!(schedule.status.as_str(), "draft" | "active") {
        Some("Only a draft or active accrual schedule with a recorded version can be cancelled here.".to_owned())
    } else {
        Some("Only draft or active accrual schedules can be cancelled here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualDecisionDraft {
    pub schedule_id: String,
    pub expected_version: i64,
    pub approve: bool,
    pub reason: String,
    pub description: String,
}

pub fn build_accrual_decision(
    schedule: &AccrualSchedule,
    workspace: &AccrualWorkspace,
    approve: bool,
    reason: &str,
) -> Result<AccrualDecisionDraft, String> {
    let version = if approve {
        if !can_approve_accrual(schedule, workspace) {
            return Err(
                accrual_approve_note(schedule, workspace).unwrap_or_else(|| {
                    "Refresh the accrual schedule, then decide it again.".to_owned()
                }),
            );
        }
        accrual_approve_basis(schedule, workspace.current_user_id.as_deref())
    } else {
        if !can_cancel_accrual(schedule, workspace) {
            return Err(accrual_cancel_note(schedule, workspace).unwrap_or_else(|| {
                "Refresh the accrual schedule, then decide it again.".to_owned()
            }));
        }
        accrual_cancel_basis(schedule)
    }
    .ok_or_else(|| "Refresh the accrual schedule, then decide it again.".to_owned())?;
    validate_accrual_decision(version, reason)?;
    Ok(AccrualDecisionDraft {
        schedule_id: schedule.id.clone(),
        expected_version: version,
        approve,
        reason: reason.trim().to_owned(),
        description: schedule.description.clone(),
    })
}

pub fn accrual_decision_notice(decided: &DecidedAccrual, draft: &AccrualDecisionDraft) -> String {
    format!(
        "Accrual schedule {} {} — server confirms status {} (version {}).",
        draft.description,
        if draft.approve {
            "approved"
        } else {
            "cancelled"
        },
        decided.status,
        decided.version
    )
}

pub fn confirm_accrual_decision(
    decided: &DecidedAccrual,
    draft: &AccrualDecisionDraft,
    found: &AccrualWorkspace,
) -> Result<(), String> {
    if decided.id != draft.schedule_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different accrual schedule."
                .into(),
        );
    }
    let Some(item) = found
        .schedules
        .iter()
        .find(|item| item.id == draft.schedule_id)
    else {
        return Err("Confirmation mismatch: the accrual schedule was not found on re-read.".into());
    };
    if item.status != decided.status {
        return Err("Confirmation mismatch: the accrual schedule status differs.".into());
    }
    if item.version != decided.version {
        return Err("Confirmation mismatch: the accrual schedule version differs.".into());
    }
    Ok(())
}

pub fn can_prepare_accrual(schedule: &AccrualSchedule, workspace: &AccrualWorkspace) -> bool {
    schedule.status == "active"
        && workspace.access.can_write()
        && !workspace
            .runs
            .iter()
            .any(|run| run.schedule_id == schedule.id && run.status == "prepared")
}

pub fn accrual_prepare_note(
    schedule: &AccrualSchedule,
    workspace: &AccrualWorkspace,
) -> Option<String> {
    if can_prepare_accrual(schedule, workspace) {
        None
    } else if schedule.status == "draft" {
        Some("Approve this accrual schedule before preparing its next period run.".to_owned())
    } else if schedule.status == "cancelled" {
        Some("This accrual schedule was cancelled and cannot prepare a run.".to_owned())
    } else if schedule.status == "completed" {
        Some("This accrual schedule is completed and has no period left to prepare.".to_owned())
    } else if schedule.status == "active"
        && workspace
            .runs
            .iter()
            .any(|run| run.schedule_id == schedule.id && run.status == "prepared")
    {
        Some(
            "A prepared run already exists for this schedule. Post or reject that run before preparing another."
                .to_owned(),
        )
    } else if schedule.status == "active" && !workspace.access.can_write() {
        Some(
            "Your role can view this accrual schedule but cannot prepare a run. Preparing needs the finance.write permission."
                .to_owned(),
        )
    } else {
        Some("Only an active accrual schedule can prepare its next period run here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualPrepareDraft {
    pub schedule_id: String,
    pub description: String,
}

pub fn build_accrual_prepare(
    schedule: &AccrualSchedule,
    workspace: &AccrualWorkspace,
) -> Result<AccrualPrepareDraft, String> {
    if !can_prepare_accrual(schedule, workspace) {
        return Err(
            accrual_prepare_note(schedule, workspace).unwrap_or_else(|| {
                "Refresh the accrual schedule, then prepare its run again.".to_owned()
            }),
        );
    }
    Ok(AccrualPrepareDraft {
        schedule_id: schedule.id.clone(),
        description: schedule.description.clone(),
    })
}

pub fn accrual_prepare_notice(
    prepared: &PreparedAccrualRun,
    draft: &AccrualPrepareDraft,
) -> String {
    format!(
        "Accrual run for {} prepared — server confirms status {} (version {}), period {} to {}, amount {}.",
        draft.description,
        prepared.status,
        prepared.version,
        prepared.period_start,
        prepared.period_end,
        money(prepared.amount_minor, "")
    )
}

pub fn confirm_accrual_prepare(
    prepared: &PreparedAccrualRun,
    draft: &AccrualPrepareDraft,
    found: &AccrualWorkspace,
) -> Result<(), String> {
    if prepared.schedule_id != draft.schedule_id {
        return Err(
            "Confirmation mismatch: the prepared run is for a different accrual schedule.".into(),
        );
    }
    let Some(item) = found.runs.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the accrual run was not found on re-read.".into());
    };
    if item.schedule_id != prepared.schedule_id
        || item.status != prepared.status
        || item.version != prepared.version
        || item.journal_id != prepared.journal_id
        || item.period_start != prepared.period_start
        || item.period_end != prepared.period_end
        || item.amount_minor != prepared.amount_minor
    {
        return Err("Confirmation mismatch: the accrual run differs.".into());
    }
    Ok(())
}

pub fn accrual_post_basis(run: &AccrualRun, workspace: &AccrualWorkspace) -> Option<i64> {
    if run.status != "prepared" {
        return None;
    }
    if !accrual_different_user(workspace.current_user_id.as_deref(), &run.prepared_by) {
        return None;
    }
    let schedule = workspace
        .schedules
        .iter()
        .find(|item| item.id == run.schedule_id)?;
    if schedule.status != "active" || schedule.version != run.schedule_version {
        return None;
    }
    accrual_version(run.version)
}

pub fn can_post_accrual(run: &AccrualRun, workspace: &AccrualWorkspace) -> bool {
    accrual_post_basis(run, workspace).is_some() && workspace.access.can_approve()
}

pub fn accrual_post_note(run: &AccrualRun, workspace: &AccrualWorkspace) -> Option<String> {
    if can_post_accrual(run, workspace) {
        None
    } else if run.status == "posted" {
        Some("This accrual run is already posted.".to_owned())
    } else if run.status == "rejected" {
        Some("This accrual run was rejected and is closed.".to_owned())
    } else if run.status == "prepared"
        && accrual_same_user(workspace.current_user_id.as_deref(), &run.prepared_by)
    {
        Some(
            "Only a reviewer other than the run preparer can post this accrual run. The server refuses self-posting."
                .to_owned(),
        )
    } else if run.status == "prepared" && !workspace.access.can_approve() {
        Some(
            "Your role can view this accrual run but cannot post it. Posting needs the finance.approve permission."
                .to_owned(),
        )
    } else if run.status == "prepared" {
        Some(
            "Only a prepared accrual run on an unchanged active schedule, with a recorded version, can be posted here. Refresh the accruals, then post it again."
                .to_owned(),
        )
    } else {
        Some("Only prepared accrual runs can be posted here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualPostDraft {
    pub run_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub description: String,
    pub period_start: String,
    pub period_end: String,
    pub amount_minor: i64,
    pub currency: String,
    pub journal_id: String,
}

pub fn build_accrual_post(
    run: &AccrualRun,
    workspace: &AccrualWorkspace,
    reason: &str,
) -> Result<AccrualPostDraft, String> {
    if !can_post_accrual(run, workspace) {
        return Err(accrual_post_note(run, workspace)
            .unwrap_or_else(|| "Refresh the accrual run, then post it again.".to_owned()));
    }
    let version = accrual_post_basis(run, workspace)
        .ok_or_else(|| "Refresh the accrual run, then post it again.".to_owned())?;
    validate_accrual_decision(version, reason)?;
    Ok(AccrualPostDraft {
        run_id: run.id.clone(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        description: run.description.clone(),
        period_start: run.period_start.clone(),
        period_end: run.period_end.clone(),
        amount_minor: run.amount_minor,
        currency: run.currency.clone(),
        journal_id: run.journal_id.clone(),
    })
}

pub fn accrual_post_notice(posted: &PostedAccrualRun, draft: &AccrualPostDraft) -> String {
    format!(
        "Accrual run {} ({}) posted — server confirms status {} (version {}), journal {}.",
        draft.period_start, draft.description, posted.status, posted.version, posted.journal_id
    )
}

pub fn confirm_accrual_post(
    posted: &PostedAccrualRun,
    draft: &AccrualPostDraft,
    found: &AccrualWorkspace,
) -> Result<(), String> {
    if posted.id != draft.run_id {
        return Err(
            "Confirmation mismatch: the confirmed post is for a different accrual run.".into(),
        );
    }
    let Some(item) = found.runs.iter().find(|item| item.id == draft.run_id) else {
        return Err("Confirmation mismatch: the accrual run was not found on re-read.".into());
    };
    if item.status != posted.status
        || item.version != posted.version
        || item.journal_id != posted.journal_id
    {
        return Err("Confirmation mismatch: the accrual run differs.".into());
    }
    if item.period_start != draft.period_start || item.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the accrual run period or amount differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccrualCreateDraft {
    pub input: AccrualScheduleInput,
}

pub fn build_accrual_create(
    access: &Access,
    debit_account_id: &str,
    credit_account_id: &str,
    currency: &str,
    total: &str,
    start_date: &str,
    end_date: &str,
    frequency: &str,
    description: &str,
) -> Result<AccrualCreateDraft, String> {
    if let Some(note) = accrual_write_note(access) {
        return Err(note);
    }
    if debit_account_id.trim().is_empty() {
        return Err("Choose the debit account.".into());
    }
    if credit_account_id.trim().is_empty() {
        return Err("Choose the credit account.".into());
    }
    let input = AccrualScheduleInput {
        description: description.trim().to_owned(),
        debit_account_id: debit_account_id.trim().to_owned(),
        credit_account_id: credit_account_id.trim().to_owned(),
        currency: currency.trim().to_owned(),
        total: total.trim().to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
        frequency: frequency.trim().to_owned(),
    };
    validate_accrual_create(&input)?;
    Ok(AccrualCreateDraft { input })
}

pub fn accrual_create_notice(created: &CreatedAccrual, draft: &AccrualCreateDraft) -> String {
    format!(
        "Accrual schedule {} created — server confirms status {} (version {}), {} periods.",
        created.description, created.status, created.version, created.period_count
    )
}

pub fn confirm_accrual_create(
    created: &CreatedAccrual,
    draft: &AccrualCreateDraft,
    found: &AccrualWorkspace,
) -> Result<(), String> {
    let Some(item) = found.schedules.iter().find(|item| item.id == created.id) else {
        return Err("Confirmation mismatch: the accrual schedule was not found on re-read.".into());
    };
    let wanted_minor = parse_minor(&draft.input.total);
    if item.status != created.status
        || item.version != created.version
        || item.description != draft.input.description.trim()
        || item.debit_account_id != draft.input.debit_account_id
        || item.credit_account_id != draft.input.credit_account_id
        || !item
            .currency
            .eq_ignore_ascii_case(draft.input.currency.trim())
        || wanted_minor.is_none()
        || Some(item.total_minor) != wanted_minor
        || item.start_date != draft.input.start_date.trim()
        || item.end_date != draft.input.end_date.trim()
        || item.frequency != draft.input.frequency
    {
        return Err("Confirmation mismatch: the accrual schedule differs.".into());
    }
    Ok(())
}

pub fn year_row(closing: &YearClosing, currency: &str) -> Row {
    Row {
        id: closing.id.clone(),
        title: format!("{} to {}", closing.start_date, closing.end_date),
        sub: join_bits(&[&closing.status, &closing.reason]),
        amount: money(closing.profit_minor, currency),
    }
}

pub fn year_rows(workspace: &YearClosingWorkspace, currency: &str) -> Vec<Row> {
    workspace
        .closings
        .iter()
        .map(|item| year_row(item, currency))
        .collect()
}

pub fn year_summary(workspace: &YearClosingWorkspace) -> String {
    join_bits(&[
        &format!("{} closings", workspace.closings.len()),
        &format!(
            "{} draft",
            workspace
                .closings
                .iter()
                .filter(|item| item.status == "draft")
                .count()
        ),
        &format!(
            "{} posted",
            workspace
                .closings
                .iter()
                .filter(|item| item.status == "posted")
                .count()
        ),
    ])
}

pub fn year_account_label(workspace: &YearClosingWorkspace, account_id: &str) -> String {
    workspace
        .accounts
        .iter()
        .find(|account| account.id == account_id)
        .map(|account| join_bits(&[&account.code, &account.name]))
        .unwrap_or_else(|| account_id.to_owned())
}

pub fn year_retained_accounts<'a>(
    workspace: &'a YearClosingWorkspace,
) -> Vec<&'a YearClosingAccount> {
    workspace
        .accounts
        .iter()
        .filter(|account| account.category == "equity" && account.status == "active")
        .collect()
}

pub fn year_write_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view fiscal closings but cannot prepare one. Preparing needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn year_decide_basis(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> Option<i64> {
    let action = year_action(action)?;
    if closing.status != "draft" {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let permitted = match action {
        "post" | "reject" => {
            workspace.access.approve && accrual_different_user(current, &closing.prepared_by)
        }
        _ => {
            workspace.access.write
                && (accrual_same_user(current, &closing.prepared_by) || workspace.access.approve)
        }
    };
    if !permitted {
        return None;
    }
    accrual_version(closing.version)
}

pub fn can_decide_year(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> bool {
    year_decide_basis(closing, workspace, action).is_some()
}

pub fn year_decide_note(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
) -> Option<String> {
    if can_decide_year(closing, workspace, action) {
        return None;
    }
    let label = match year_action(action) {
        Some("post") => "post",
        Some("reject") => "reject",
        _ => "cancel",
    };
    if closing.status == "posted" {
        return Some("This fiscal closing is already posted.".to_owned());
    }
    if closing.status == "rejected" {
        return Some("This fiscal closing was rejected and is closed.".to_owned());
    }
    if closing.status == "cancelled" {
        return Some("This fiscal closing was cancelled and is closed.".to_owned());
    }
    if closing.status != "draft" {
        return Some("Only a draft fiscal closing can be decided here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    if label != "cancel" && accrual_same_user(current, &closing.prepared_by) {
        return Some(
            "Only a reviewer other than the preparer can post or reject this fiscal closing. The server refuses self-approval."
                .to_owned(),
        );
    }
    if label == "cancel"
        && !accrual_same_user(current, &closing.prepared_by)
        && !workspace.access.approve
    {
        return Some(
            "Your role can view this fiscal closing but cannot cancel it. Cancelling another preparer's closing needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if label != "cancel" && !workspace.access.approve {
        return Some(
            "Your role can view this fiscal closing but cannot decide it. Posting or rejecting needs the finance.approve permission."
                .to_owned(),
        );
    }
    if label == "cancel" && !workspace.access.write {
        return Some(
            "Your role can view this fiscal closing but cannot cancel it. Cancelling needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a draft fiscal closing with a recorded version can be decided here. Refresh the closings, then decide it again."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearDecisionDraft {
    pub closing_id: String,
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub start_date: String,
    pub end_date: String,
    pub profit_minor: i64,
}

pub fn build_year_decision(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    action: &str,
    reason: &str,
) -> Result<YearDecisionDraft, String> {
    let action = year_action(action)
        .ok_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned())?;
    if !can_decide_year(closing, workspace, action) {
        return Err(year_decide_note(closing, workspace, action)
            .unwrap_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned()));
    }
    let version = year_decide_basis(closing, workspace, action)
        .ok_or_else(|| "Refresh the fiscal closing, then decide it again.".to_owned())?;
    validate_year_closing_decision(version, reason)?;
    Ok(YearDecisionDraft {
        closing_id: closing.id.clone(),
        expected_version: version,
        action: action.to_owned(),
        reason: reason.trim().to_owned(),
        start_date: closing.start_date.clone(),
        end_date: closing.end_date.clone(),
        profit_minor: closing.profit_minor,
    })
}

pub fn year_decision_notice(decided: &DecidedYearClosing, draft: &YearDecisionDraft) -> String {
    format!(
        "Fiscal closing {} to {} {} — server confirms status {} (version {}).",
        draft.start_date, draft.end_date, draft.action, decided.status, decided.version
    )
}

pub fn confirm_year_decision(
    decided: &DecidedYearClosing,
    draft: &YearDecisionDraft,
    found: &YearClosingWorkspace,
) -> Result<(), String> {
    if decided.id != draft.closing_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different fiscal closing."
                .into(),
        );
    }
    let Some(item) = found
        .closings
        .iter()
        .find(|item| item.id == draft.closing_id)
    else {
        return Err("Confirmation mismatch: the fiscal closing was not found on re-read.".into());
    };
    if item.status != decided.status
        || item.version != decided.version
        || item.journal_id != decided.journal_id
        || item.profit_minor != decided.profit_minor
        || item.start_date != draft.start_date
        || item.end_date != draft.end_date
    {
        return Err("Confirmation mismatch: the fiscal closing differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YearPrepareDraft {
    pub input: YearClosingPrepareInput,
}

pub fn build_year_prepare(
    workspace: &YearClosingWorkspace,
    chart_id: &str,
    period_id: &str,
    retained_earnings_account_id: &str,
    start_date: &str,
    end_date: &str,
    reason: &str,
) -> Result<YearPrepareDraft, String> {
    if let Some(note) = year_write_note(&workspace.access) {
        return Err(note);
    }
    if chart_id.trim().is_empty() {
        return Err("Choose the chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose the period.".into());
    }
    let account_id = retained_earnings_account_id.trim();
    if account_id.is_empty() {
        return Err("Choose the retained earnings account.".into());
    }
    if !year_retained_accounts(workspace)
        .iter()
        .any(|account| account.id == account_id)
    {
        return Err("Choose an active equity account from this chart as retained earnings.".into());
    }
    let input = YearClosingPrepareInput {
        chart_id: chart_id.trim().to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        retained_earnings_account_id: account_id.to_owned(),
        reason: reason.trim().to_owned(),
    };
    validate_year_closing_prepare(&input)?;
    Ok(YearPrepareDraft { input })
}

pub fn year_prepare_notice(prepared: &PreparedYearClosing, draft: &YearPrepareDraft) -> String {
    format!(
        "Fiscal closing {} to {} prepared — server confirms status {} (version {}), profit {}.",
        draft.input.start_date,
        draft.input.end_date,
        prepared.status,
        prepared.version,
        money(prepared.profit_minor, "")
    )
}

pub fn confirm_year_prepare(
    prepared: &PreparedYearClosing,
    draft: &YearPrepareDraft,
    found: &YearClosingWorkspace,
) -> Result<(), String> {
    let Some(item) = found.closings.iter().find(|item| item.id == prepared.id) else {
        return Err("Confirmation mismatch: the fiscal closing was not found on re-read.".into());
    };
    if item.status != prepared.status
        || item.version != prepared.version
        || item.profit_minor != prepared.profit_minor
        || item.chart_id != draft.input.chart_id.trim()
        || item.start_date != draft.input.start_date.trim()
        || item.end_date != draft.input.end_date.trim()
        || item.period_id != draft.input.period_id.trim()
        || item.retained_earnings_account_id != draft.input.retained_earnings_account_id.trim()
    {
        return Err("Confirmation mismatch: the fiscal closing differs.".into());
    }
    Ok(())
}

pub fn period_row(period: &PeriodRef) -> Row {
    let range = format!("{} to {}", period.start_date, period.end_date);
    Row {
        id: period.id.clone(),
        title: if period.name.trim().is_empty() {
            period.id.clone()
        } else {
            period.name.clone()
        },
        sub: join_bits(&[&period.state, &range]),
        amount: range,
    }
}

pub fn period_rows(page: &PeriodPage) -> Vec<Row> {
    page.items.iter().map(period_row).collect()
}

pub fn period_summary(page: &PeriodPage) -> String {
    join_bits(&[
        &format!("{} periods", page.items.len()),
        &format!(
            "{} open",
            page.items.iter().filter(|item| item.state == "open").count()
        ),
        &format!(
            "{} closing",
            page.items
                .iter()
                .filter(|item| item.state == "closing")
                .count()
        ),
        &format!(
            "{} closed",
            page.items
                .iter()
                .filter(|item| item.state == "closed")
                .count()
        ),
    ])
}

pub fn period_write_note(access: &Access) -> Option<String> {
    if access.write {
        None
    } else {
        Some(
            "Your role can view periods but cannot create one or begin a close. That needs the finance.write permission."
                .to_owned(),
        )
    }
}

fn period_close_clear(workspace: &PeriodCloseWorkspace) -> bool {
    workspace.blockers == 0
        && workspace.supplier_bills == 0
        && workspace.supplier_bank == 0
        && workspace.refunds == 0
        && workspace.vat_ready != Some(false)
}

pub fn period_blocker_line(workspace: &PeriodCloseWorkspace) -> String {
    if period_close_clear(workspace) {
        return "Clear — no close blockers in this snapshot. The server re-checks before beginning or closing.".to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    let readiness = &workspace.readiness;
    if readiness.draft_journals > 0 {
        parts.push(format!("{} draft journals", readiness.draft_journals));
    }
    if readiness.draft_invoices > 0 {
        parts.push(format!("{} draft invoices", readiness.draft_invoices));
    }
    if readiness.unmatched_bank > 0 {
        parts.push(format!("{} unmatched bank rows", readiness.unmatched_bank));
    }
    if readiness.open_manufacturing > 0 {
        parts.push(format!(
            "{} open manufacturing orders",
            readiness.open_manufacturing
        ));
    }
    if readiness.pending_calculations > 0 {
        parts.push(format!(
            "{} pending calculation runs",
            readiness.pending_calculations
        ));
    }
    if workspace.pending_tax > 0 {
        parts.push(format!("{} pending tax reviews", workspace.pending_tax));
    }
    if workspace.pending_source_tasks > 0 {
        parts.push(format!(
            "{} pending source tasks",
            workspace.pending_source_tasks
        ));
    }
    if workspace.supplier_bills > 0 {
        parts.push(format!("{} supplier bills", workspace.supplier_bills));
    }
    if workspace.supplier_bank > 0 {
        parts.push(format!(
            "{} supplier bank instructions",
            workspace.supplier_bank
        ));
    }
    if workspace.refunds > 0 {
        parts.push(format!("{} refunds", workspace.refunds));
    }
    if !workspace.reconciliation_ready {
        parts.push("control reconciliations are not ready".to_owned());
    }
    if workspace.vat_ready == Some(false) {
        parts.push("statutory VAT evidence is not ready".to_owned());
    }
    format!("Blocked by {}.", parts.join(", "))
}

pub fn can_begin_period_close(workspace: &PeriodCloseWorkspace) -> bool {
    workspace.period.state == "open"
        && workspace.access.write
        && period_close_clear(workspace)
}

pub fn period_begin_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_begin_period_close(workspace) {
        return None;
    }
    if workspace.period.state != "open" {
        return Some("Only an open period can begin close.".to_owned());
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot begin its close. Beginning a close needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(format!(
        "{} Resolve these before beginning close.",
        period_blocker_line(workspace)
    ))
}

fn period_close_version(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    accrual_version(workspace.period.close_version)
}

pub fn period_cancel_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closing" || !workspace.access.write {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_same_user(current, started_by) && !workspace.access.approve {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_cancel_period_close(workspace: &PeriodCloseWorkspace) -> bool {
    period_cancel_basis(workspace).is_some()
}

pub fn period_cancel_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_cancel_period_close(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("This period is open, so there is no prepared close to cancel.".to_owned());
    }
    if workspace.period.state == "closed" {
        return Some("This period is already closed.".to_owned());
    }
    if workspace.period.state != "closing" {
        return Some("Only a period in closing can have its preparation cancelled.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_same_user(current, started_by) && !workspace.access.approve {
        return Some(
            "Only the preparer, or a finance.write holder who also has finance.approve, can cancel this close preparation. The server refuses anyone else."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot cancel its close preparation. Cancelling needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a closing period with a recorded close version can be cancelled here. Refresh the period, then cancel it again."
            .to_owned(),
    )
}

pub fn period_close_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closing"
        || !workspace.access.write
        || !workspace.access.approve
        || !period_close_clear(workspace)
    {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if !accrual_different_user(current, started_by) {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_close_period(workspace: &PeriodCloseWorkspace) -> bool {
    period_close_basis(workspace).is_some()
}

pub fn period_close_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_close_period(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("Begin the close before approving it.".to_owned());
    }
    if workspace.period.state == "closed" {
        return Some("This period is already closed.".to_owned());
    }
    if workspace.period.state != "closing" {
        return Some("Only a period in closing can be closed here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let started_by = workspace.period.close_started_by.as_deref().unwrap_or("");
    if accrual_same_user(current, started_by) {
        return Some(
            "A different person than the preparer must approve this close. The server refuses self-approval."
                .to_owned(),
        );
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this period but cannot approve its close. Closing needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot approve its close. Closing needs the finance.write permission."
                .to_owned(),
        );
    }
    if !period_close_clear(workspace) {
        return Some(format!(
            "{} Resolve these before approving the close.",
            period_blocker_line(workspace)
        ));
    }
    Some(
        "Only a closing period with a recorded close version can be closed here. Refresh the period, then close it again."
            .to_owned(),
    )
}

pub fn period_reopen_basis(workspace: &PeriodCloseWorkspace) -> Option<i64> {
    if workspace.period.state != "closed"
        || !workspace.access.write
        || !workspace.access.approve
    {
        return None;
    }
    let current = workspace.current_user_id.as_deref();
    let closed_by = workspace.period.closed_by.as_deref().unwrap_or("");
    if !accrual_different_user(current, closed_by) {
        return None;
    }
    period_close_version(workspace)
}

pub fn can_reopen_period(workspace: &PeriodCloseWorkspace) -> bool {
    period_reopen_basis(workspace).is_some()
}

pub fn period_reopen_note(workspace: &PeriodCloseWorkspace) -> Option<String> {
    if can_reopen_period(workspace) {
        return None;
    }
    if workspace.period.state == "open" {
        return Some("This period is open, so it cannot be reopened.".to_owned());
    }
    if workspace.period.state == "closing" {
        return Some("Cancel or close this preparation first; a closing period cannot be reopened.".to_owned());
    }
    if workspace.period.state != "closed" {
        return Some("Only a closed period can be reopened here.".to_owned());
    }
    let current = workspace.current_user_id.as_deref();
    let closed_by = workspace.period.closed_by.as_deref().unwrap_or("");
    if accrual_same_user(current, closed_by) {
        return Some(
            "A different approver than the person who closed this period must reopen it. The server refuses self-reopening."
                .to_owned(),
        );
    }
    if !workspace.access.approve {
        return Some(
            "Your role can view this period but cannot reopen it. Reopening needs the finance.write and finance.approve permissions."
                .to_owned(),
        );
    }
    if !workspace.access.write {
        return Some(
            "Your role can view this period but cannot reopen it. Reopening needs the finance.write permission."
                .to_owned(),
        );
    }
    Some(
        "Only a closed period with a recorded close version can be reopened here. Refresh the period, then reopen it again."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodActionDraft {
    pub period_id: String,
    pub action: String,
    pub expected_version: Option<i64>,
    pub text: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

pub fn build_period_action(
    workspace: &PeriodCloseWorkspace,
    action: &str,
    text: &str,
) -> Result<PeriodActionDraft, String> {
    let action = period_action(action)
        .ok_or_else(|| "Refresh the period, then decide it again.".to_owned())?;
    let period = &workspace.period;
    let refresh = || "Refresh the period, then decide it again.".to_owned();
    let (expected_version, kept) = match action {
        "begin" => {
            if !can_begin_period_close(workspace) {
                return Err(period_begin_note(workspace).unwrap_or_else(refresh));
            }
            (None, String::new())
        }
        "cancel" => {
            let version = period_cancel_basis(workspace)
                .ok_or_else(|| period_cancel_note(workspace).unwrap_or_else(refresh))?;
            validate_period_cancel(version, text)?;
            (Some(version), text.trim().to_owned())
        }
        "close" => {
            let version = period_close_basis(workspace)
                .ok_or_else(|| period_close_note(workspace).unwrap_or_else(refresh))?;
            validate_period_proof(version, text)?;
            (Some(version), text.trim().to_owned())
        }
        _ => {
            let version = period_reopen_basis(workspace)
                .ok_or_else(|| period_reopen_note(workspace).unwrap_or_else(refresh))?;
            validate_period_proof(version, text)?;
            (Some(version), text.trim().to_owned())
        }
    };
    Ok(PeriodActionDraft {
        period_id: period.id.clone(),
        action: action.to_owned(),
        expected_version,
        text: kept,
        name: period.name.clone(),
        start_date: period.start_date.clone(),
        end_date: period.end_date.clone(),
    })
}

pub fn period_action_notice(result: &PeriodCloseResult, draft: &PeriodActionDraft) -> String {
    let verb = match draft.action.as_str() {
        "begin" => "close begun",
        "cancel" => "close preparation cancelled",
        "close" => "closed",
        _ => "reopened",
    };
    format!(
        "Period {} ({} to {}) {} — server confirms state {} (close version {}).",
        draft.name, draft.start_date, draft.end_date, verb, result.state, result.version
    )
}

pub fn confirm_period_action(
    result: &PeriodCloseResult,
    draft: &PeriodActionDraft,
    found: &PeriodCloseWorkspace,
) -> Result<(), String> {
    if result.id != draft.period_id || found.period.id != draft.period_id {
        return Err(
            "Confirmation mismatch: the confirmed action is for a different period.".into(),
        );
    }
    let hash_ok = if result.reconciliation_hash.is_empty() {
        found.period.reconciliation_hash.is_none()
    } else {
        found.period.reconciliation_hash.as_deref() == Some(result.reconciliation_hash.as_str())
    };
    if found.period.state != result.state
        || found.period.close_version != result.version
        || found.period.name != draft.name
        || found.period.start_date != draft.start_date
        || found.period.end_date != draft.end_date
        || !hash_ok
    {
        return Err("Confirmation mismatch: the period differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodCreateDraft {
    pub input: PeriodCreateInput,
}

pub fn build_period_create(
    access: &Access,
    name: &str,
    start_date: &str,
    end_date: &str,
) -> Result<PeriodCreateDraft, String> {
    if let Some(note) = period_write_note(access) {
        return Err(note);
    }
    let input = PeriodCreateInput {
        name: name.trim().to_owned(),
        start_date: start_date.trim().to_owned(),
        end_date: end_date.trim().to_owned(),
    };
    validate_period_create(&input)?;
    Ok(PeriodCreateDraft { input })
}

pub fn period_create_notice(created: &CreatedPeriod, draft: &PeriodCreateDraft) -> String {
    format!(
        "Period {} ({} to {}) created — server confirms state {}.",
        created.name, draft.input.start_date, draft.input.end_date, created.state
    )
}

pub fn confirm_period_create(
    created: &CreatedPeriod,
    draft: &PeriodCreateDraft,
    found: &[PeriodRef],
) -> Result<(), String> {
    let Some(item) = found.iter().find(|item| item.id == created.id) else {
        return Err("Confirmation mismatch: the period was not found on re-read.".into());
    };
    if item.name != created.name
        || item.start_date != created.start_date
        || item.end_date != created.end_date
        || item.state != created.state
        || created.name != draft.input.name.trim()
        || created.start_date != draft.input.start_date.trim()
        || created.end_date != draft.input.end_date.trim()
    {
        return Err("Confirmation mismatch: the period differs.".into());
    }
    Ok(())
}

fn same_person(detail: &PaymentDetail, actor: Option<&str>) -> bool {
    match (&detail.current_user_id, actor) {
        (Some(current), Some(who)) => {
            !current.is_empty() && !who.trim().is_empty() && current == who
        }
        _ => false,
    }
}

fn different_person(detail: &PaymentDetail, actor: Option<&str>) -> bool {
    match (&detail.current_user_id, actor) {
        (Some(current), Some(who)) => {
            !current.trim().is_empty() && !who.trim().is_empty() && current != who
        }
        _ => false,
    }
}

pub fn pay_approve_basis(detail: &PaymentDetail) -> Option<i64> {
    if !matches!(detail.payment.status.as_str(), "draft" | "in_review") {
        return None;
    }
    if !different_person(detail, Some(&detail.created_by)) {
        return None;
    }
    let version = detail.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_approve_payment(detail: &PaymentDetail) -> bool {
    pay_approve_basis(detail).is_some()
        && detail.access.can_write()
        && detail.access.can_approve()
}

pub fn pay_approve_note(detail: &PaymentDetail) -> Option<String> {
    if can_approve_payment(detail) {
        None
    } else if detail.payment.status == "approved" {
        Some("This payment is already approved.".to_owned())
    } else if detail.payment.status == "released" {
        Some("This payment is released.".to_owned())
    } else if matches!(detail.payment.status.as_str(), "draft" | "in_review")
        && same_person(detail, Some(&detail.created_by))
    {
        Some(
            "Only a reviewer other than the payment creator can approve this payment. The server refuses self-approval."
                .to_owned(),
        )
    } else if matches!(detail.payment.status.as_str(), "draft" | "in_review")
        && (!detail.access.can_write() || !detail.access.can_approve())
    {
        Some(
            "Your role can view this payment but cannot approve it. Approving needs the finance.write and finance.approve permissions."
                .to_owned(),
        )
    } else if matches!(detail.payment.status.as_str(), "draft" | "in_review") {
        Some(
            "Only a draft or in-review payment with a recorded version can be approved here."
                .to_owned(),
        )
    } else {
        Some("Only draft or in-review payments can be approved here.".to_owned())
    }
}

pub fn pay_release_basis(detail: &PaymentDetail) -> Option<i64> {
    if detail.payment.status != "approved" {
        return None;
    }
    if !different_person(detail, Some(&detail.created_by))
        || !different_person(detail, detail.approved_by.as_deref())
    {
        return None;
    }
    if detail
        .bank_account
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        return None;
    }
    let version = detail.version;
    if !(1..=9_007_199_254_740_990).contains(&version) {
        return None;
    }
    Some(version)
}

pub fn can_release_payment(detail: &PaymentDetail) -> bool {
    pay_release_basis(detail).is_some() && detail.access.can_pay()
}

pub fn pay_release_note(detail: &PaymentDetail) -> Option<String> {
    if can_release_payment(detail) {
        None
    } else if matches!(detail.payment.status.as_str(), "draft" | "in_review") {
        Some("This payment must be approved before it can be released.".to_owned())
    } else if detail.payment.status == "released" {
        Some("This payment is already released.".to_owned())
    } else if detail.payment.status == "approved"
        && (same_person(detail, Some(&detail.created_by))
            || same_person(detail, detail.approved_by.as_deref()))
    {
        Some(
            "Only a third person other than the creator and approver can release this payment."
                .to_owned(),
        )
    } else if detail.payment.status == "approved"
        && detail
            .bank_account
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        Some(
            "Assign a bank ledger account before release. This payment has no bank account, so the server will refuse release."
                .to_owned(),
        )
    } else if detail.payment.status == "approved" && !detail.access.can_pay() {
        Some(
            "Your role can view this payment but cannot release it. Releasing needs the finance.write and finance.pay permissions."
                .to_owned(),
        )
    } else if detail.payment.status == "approved" {
        Some("Only an approved payment with a recorded version can be released here.".to_owned())
    } else {
        Some("Only approved payments can be released here.".to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayDraft {
    pub payment_id: String,
    pub expected_version: i64,
    pub approve: bool,
    pub proof: String,
    pub amount_minor: i64,
    pub currency: String,
    pub number: String,
}

pub fn build_pay_decision(
    detail: &PaymentDetail,
    approve: bool,
    proof: &str,
) -> Result<PayDraft, String> {
    if approve && !can_approve_payment(detail) {
        return Err(pay_approve_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then decide it again.".to_owned()));
    }
    if !approve && !can_release_payment(detail) {
        return Err(pay_release_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then decide it again.".to_owned()));
    }
    let version = if approve {
        pay_approve_basis(detail)
    } else {
        pay_release_basis(detail)
    }
    .ok_or_else(|| "Refresh the payment, then decide it again.".to_owned())?;
    validate_decision(version, proof, approve)?;
    Ok(PayDraft {
        payment_id: detail.payment.id.clone(),
        expected_version: version,
        approve,
        proof: proof.trim().to_owned(),
        amount_minor: detail.payment.amount_minor,
        currency: detail.payment.currency.clone(),
        number: detail.payment.number.clone(),
    })
}

pub fn pay_decision_notice(decided: &DecidedPayment, draft: &PayDraft) -> String {
    format!(
        "Payment {} {} — server confirms status {} (version {}), amount {}.",
        draft.number,
        if draft.approve {
            "approved"
        } else {
            "released"
        },
        decided.status,
        decided.version,
        money(draft.amount_minor, &draft.currency)
    )
}

pub fn confirm_pay_decision(
    decided: &DecidedPayment,
    draft: &PayDraft,
    found: &PaymentDetail,
) -> Result<(), String> {
    if decided.id != draft.payment_id {
        return Err(
            "Confirmation mismatch: the confirmed decision is for a different payment.".into(),
        );
    }
    if found.payment.id != draft.payment_id {
        return Err("Confirmation mismatch: the payment record is a different payment.".into());
    }
    if found.payment.status != decided.status {
        return Err("Confirmation mismatch: the payment record status differs.".into());
    }
    if found.version != decided.version {
        return Err("Confirmation mismatch: the payment record version differs.".into());
    }
    if !found.payment.currency.eq_ignore_ascii_case(&draft.currency) {
        return Err("Confirmation mismatch: the payment record currency differs.".into());
    }
    if found.payment.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the payment record amount differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPayDecision {
    input: PayDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PayDecisionAttempt {
    key: String,
    input: PayDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PayDecisionReceipt {
    decided: DecidedPayment,
    input: PayDraft,
}

fn held_pay_uncertain(
    held: Option<&PreparedPayDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_pay_line(held: &PreparedPayDecision) -> String {
    format!(
        "Result unknown: this {} may already have applied. Try again resends exactly this {} (amount {}) under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the payment list, or reload, to see whether it landed before changing anything.",
        if held.input.approve {
            "approval"
        } else {
            "release"
        },
        if held.input.approve {
            "approval"
        } else {
            "release"
        },
        money(held.input.amount_minor, &held.input.currency)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedApprove {
    input: ApproveDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ApproveAttempt {
    key: String,
    input: ApproveDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ApproveReceipt {
    approved: ApprovedRefund,
    input: ApproveDraft,
}

fn held_approve_uncertain(
    held: Option<&PreparedApprove>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_approve_line(held: &PreparedApprove) -> String {
    format!(
        "Result unknown: this approval may already have applied. Try again resends exactly this approval (amount {}) under the same reference, so it cannot approve twice. Terms are locked until this resolves — check the refund list, or reload, to see whether it landed before changing anything.",
        money(held.input.amount_minor, &held.input.currency)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedRefundPrepare {
    input: RefundPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RefundPrepareAttempt {
    key: String,
    input: RefundPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RefundPrepareReceipt {
    prepared: PreparedRefundInstruction,
    input: RefundPrepareDraft,
}

fn held_refund_prepare_uncertain(
    held: Option<&PreparedRefundPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_refund_prepare_line(held: &PreparedRefundPrepare) -> String {
    format!(
        "Result unknown: this payout instruction may already be prepared (amount {}). Try again resends exactly this instruction under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the refund record, or reload, to see whether it landed before changing anything.",
        money(held.input.amount_minor, &held.input.currency)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedReconcile {
    input: ReconcileDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReconcileAttempt {
    key: String,
    input: ReconcileDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReconcileReceipt {
    reconciled: Reconciled,
    input: ReconcileDraft,
}

fn held_reconcile_uncertain(
    held: Option<&PreparedReconcile>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_reconcile_line(held: &PreparedReconcile) -> String {
    format!(
        "Result unknown: this match may already have applied. Try again resends exactly this match (payment {}) under the same reference, so it cannot match twice. Terms are locked until this resolves — check the bank list, or reload, to see whether it landed before changing anything.",
        held.input.matched_id
    )
}

#[derive(Clone)]
struct BankPort(Arc<dyn FinancePort>);

impl PartialEq for BankPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn BankReconcileView(port: BankPort) -> Element {
    BankReconcileForm(port.0)
}

#[component]
fn JournalDetailView(detail: JournalDetail) -> Element {
    let mut reviewed = use_signal(Vec::<usize>::new);
    let currency = detail.journal.currency.clone();
    let total = detail.lines.len();
    let done = reviewed
        .read()
        .iter()
        .filter(|index| **index < total)
        .count();
    let balanced = detail.balanced();
    let status = review_line(done, total, balanced);
    let debit_total = if detail.lines.is_empty() {
        "—".to_owned()
    } else {
        money(detail.debit_total, &currency)
    };
    let credit_total = if detail.lines.is_empty() {
        "—".to_owned()
    } else {
        money(detail.credit_total, &currency)
    };
    rsx! {
        {journal_detail(&detail.journal)}
        div { class: "fin-lines-wrap",
            table { class: "fin-lines", aria_label: "Journal lines",
                thead {
                    tr {
                        th { scope: "col", "Account" }
                        th { scope: "col", "Description" }
                        th { scope: "col", class: "fin-num", "Debit" }
                        th { scope: "col", class: "fin-num", "Credit" }
                        th { scope: "col", "Reviewed" }
                    }
                }
                tbody {
                    if detail.lines.is_empty() {
                        tr { td { colspan: "5", class: "fin-muted", "No lines were returned for this journal." } }
                    }
                    for (index, line) in detail.lines.iter().enumerate() {
                        tr { key: "{index}",
                            td { "{line_account_label(line, index)}" }
                            td { "{line_desc(line)}" }
                            td { class: "fin-num", "{money(line.debit_minor, &currency)}" }
                            td { class: "fin-num", "{money(line.credit_minor, &currency)}" }
                            td {
                                input {
                                    class: "fin-check",
                                    r#type: "checkbox",
                                    checked: reviewed.read().contains(&index),
                                    aria_label: "Mark line {index + 1} reviewed",
                                    onclick: move |_| {
                                        let mut marks = reviewed.write();
                                        if let Some(at) = marks.iter().position(|mark| *mark == index) {
                                            marks.remove(at);
                                        } else {
                                            marks.push(index);
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
                tfoot {
                    tr {
                        th { scope: "row", colspan: "2", "Totals" }
                        td { class: "fin-num", "{debit_total}" }
                        td { class: "fin-num", "{credit_total}" }
                        td {}
                    }
                }
            }
        }
        p { class: if balanced { "fin-balance-ok" } else { "fin-balance-bad" }, role: "status", "{balance_line(&detail)}" }
        p { class: "fin-muted", aria_live: "polite", "{status}" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: String,
    version: i64,
    key: String,
}

#[derive(Clone)]
struct VoidPort(Arc<dyn FinancePort>);

impl PartialEq for VoidPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn InvoiceVoidView(port: VoidPort, detail: InvoiceDetail, done: Callback<()>) -> Element {
    InvoiceVoid(port.0, detail, done)
}

#[allow(non_snake_case)]
fn InvoiceVoid(port: Arc<dyn FinancePort>, detail: InvoiceDetail, done: Callback<()>) -> Element {
    let attempt = use_signal(|| None::<Attempt>);
    let nonce = use_signal(|| 0u64);
    let failed = use_signal(|| None::<(String, FinanceError)>);
    let notice = use_signal(|| None::<(String, String)>);
    let mut confirm = use_signal(|| false);
    let third = port.clone();
    let action = use_resource(move || {
        let p = third.clone();
        async move {
            let _run = nonce.read();
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.void_invoice(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*action.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(voided) => {
                let mut m = notice;
                m.set(Some((voided.id.clone(), void_notice(&voided))));
                let mut c = confirm;
                c.set(false);
                done.call(());
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some((current.id, error)));
            }
        }
    });
    let current_id = detail.invoice.id.clone();
    let busy = match &*attempt.read() {
        Some(a) => a.id == current_id,
        None => false,
    };
    let fail = failed
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, error)| error);
    let text = notice
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, message)| message);
    let asking = *confirm.read();
    let version = detail.version;
    let submit = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let id = current_id.clone();
        let mut a = attempt;
        a.set(Some(Attempt {
            version,
            key: command_key(&id, version),
            id,
        }));
        let mut n = nonce;
        n.set(*nonce.read() + 1);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
    });
    let refresh = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut c = confirm;
        c.set(false);
        done.call(());
    });
    if can_void(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-void-title", "Void this invoice" }
                if asking {
                    p { class: "fin-muted", "Voiding sets this draft to voided and clears its outstanding amount. The server checks your finance.write permission." }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-danger",
                            disabled: busy,
                            onclick: move |_| submit.call(()),
                            if busy { "Voiding…" } else { "Void invoice" }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy,
                            onclick: move |_| confirm.set(false),
                            "Keep draft"
                        }
                    }
                } else {
                    button {
                        class: "fin-btn fin-btn-danger",
                        disabled: busy,
                        onclick: move |_| confirm.set(true),
                        "Void invoice"
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending void request…" }
                }
                if let Some(message) = &text {
                    p { class: "fin-balance-ok", role: "status", "{message}" }
                }
                if let Some(error) = &fail {
                    div { class: "fin-void-fail",
                        p { class: "fin-error", role: "alert", "{error_line(error)}" }
                        div { class: "fin-void-actions",
                            if *error == FinanceError::Unauthorized {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Try again"
                                }
                            } else {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| submit.call(()),
                                    "Try again"
                                }
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Refresh invoice"
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if let Some(note) = void_note(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "{note}" }
            }
        }
    } else {
        rsx! {}
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReceiptState {
    created: CreatedJournal,
    input: JournalDraftInput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Prepared {
    input: JournalDraftInput,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CreateAttempt {
    key: String,
    input: JournalDraftInput,
    base: String,
}

fn held_uncertain(held: Option<&Prepared>, failed: Option<&(String, FinanceError)>) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_line(held: &Prepared) -> String {
    let total = draft_totals(&held.input.lines)
        .map(|(debit, _)| money(debit, &held.input.currency))
        .unwrap_or_else(|| held.input.currency.clone());
    format!(
        "Result unknown: this attempt may already have reached the server. Try again resends exactly this journal (total {total}) under the same reference, so it cannot create a duplicate. Terms are locked until this resolves — check the journal list, or reload, to see whether it landed before changing anything."
    )
}

#[derive(Clone)]
struct CreatePort(Arc<dyn FinancePort>);

impl PartialEq for CreatePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn JournalCreateView(port: CreatePort, done: Callback<String>) -> Element {
    JournalCreateForm(port.0, done)
}

#[allow(non_snake_case)]
fn JournalCreateForm(port: Arc<dyn FinancePort>, done: Callback<String>) -> Element {
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let second = port.clone();
    let periods_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_periods().await }
    });
    let charts_gate = charts_res;
    let periods_gate = periods_res;
    let access_port = port.clone();
    let access_res = use_resource(move || {
        let p = access_port.clone();
        async move {
            let _charts = charts_gate.read().clone();
            let _periods = periods_gate.read().clone();
            p.access().await
        }
    });
    let mut chart_sel = use_signal(String::new);
    let mut period_sel = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut fx_in = use_signal(String::new);
    let mut memo_in = use_signal(String::new);
    let mut lines_sig = use_signal(|| vec![LineForm::blank(), LineForm::blank()]);
    let mut prepared = use_signal(|| None::<Prepared>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<CreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let mut receipt = use_signal(|| None::<ReceiptState>);
    let chart_sig = chart_sel;
    let third = port.clone();
    let accounts_res = use_resource(move || {
        let p = third.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first) = charts.first() {
                let id = first.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_journal(&a.input, &a.base, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                let totals_ok = draft_totals(&current.input.lines)
                    == Some((created.debit_minor, created.credit_minor));
                let base_ok = created
                    .base_currency
                    .eq_ignore_ascii_case(current.base.trim());
                if totals_ok && base_ok {
                    latched_uncertain.set(false);
                    receipt.set(Some(ReceiptState {
                        created: created.clone(),
                        input: current.input.clone(),
                    }));
                    prepared.set(None);
                    failed.set(None);
                    prep_error.set(None);
                    done.call(created.id.clone());
                } else {
                    latched_uncertain.set(true);
                    failed.set(Some((
                        current.key.clone(),
                        FinanceError::Unavailable(
                            "The server confirmation did not match the prepared journal, so nothing was shown as created. Check the journal list, or reload, to see whether it landed before changing anything."
                                .into(),
                        ),
                    )));
                }
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_journal_detail(&found.created.id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let chart_now = chart_sel.read().clone();
    let effective_chart = if !chart_now.is_empty() {
        chart_now.clone()
    } else {
        charts_now
            .first()
            .map(|chart| chart.id.clone())
            .unwrap_or_default()
    };
    let base_now = charts_now
        .iter()
        .find(|chart| chart.id == effective_chart)
        .map(|chart| chart.base_currency.clone())
        .unwrap_or_default();
    let currency_typed = currency_in.read().clone();
    let currency_now = if currency_typed.trim().is_empty() {
        base_now.clone()
    } else {
        currency_typed.trim().to_uppercase()
    };
    let foreign = !base_now.is_empty() && currency_now != base_now.to_uppercase();
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let entry_now = entry_date.read().clone();
    let fx_now = fx_in.read().clone();
    let memo_now = memo_in.read().clone();
    let period_now = period_sel.read().clone();
    let lines_now = lines_sig.read().clone();
    let totals = form_totals(&lines_now);
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let notice_now = notice.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = prepared_now.is_some()
        && (*latched_uncertain.read()
            || held_uncertain(prepared_now.as_ref(), failed_now.as_ref()));
    let locked = busy || uncertain;
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let accounts_known = accounts_now.clone();
    let base_for_prepare = base_now.clone();
    let chart_for_prepare = effective_chart.clone();
    let periods_for_prepare = periods_now.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read() || held_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            if let Some(held_item) = &held_now {
                prep_error.set(Some(uncertain_line(held_item)));
            }
            return;
        }
        let chart_v = chart_for_prepare.clone();
        let period_v = period_sel.read().clone();
        let entry_v = entry_date.read().clone();
        let currency_v = currency_in.read().clone();
        let fx_v = fx_in.read().clone();
        let memo_v = memo_in.read().clone();
        let lines_v = lines_sig.read().clone();
        let effective_currency = if currency_v.trim().is_empty() {
            base_for_prepare.clone()
        } else {
            currency_v.clone()
        };
        let built = build_journal_draft(
            &chart_v,
            &period_v,
            &entry_v,
            &effective_currency,
            &fx_v,
            &memo_v,
            &base_for_prepare,
            &lines_v,
        );
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                let known: Vec<String> = accounts_known
                    .iter()
                    .map(|account| account.id.clone())
                    .collect();
                if let Some(message) =
                    period_date_block(&periods_for_prepare, &input.period_id, &input.entry_date)
                {
                    prep_error.set(Some(message));
                    prepared.set(None);
                } else if input
                    .lines
                    .iter()
                    .any(|line| !known.contains(&line.account_id))
                {
                    prep_error.set(Some(
                        "Choose an active account in this chart for every line.".to_owned(),
                    ));
                    prepared.set(None);
                } else {
                    match erpx_client::new_intent_nonce().and_then(|nonce| create_key(&nonce)) {
                        Some(key) => {
                            prepared.set(Some(Prepared { input, key }));
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                            receipt.set(None);
                        }
                        None => {
                            prep_error.set(Some(
                                "A secure reference is unavailable — reload the page, then try again."
                                    .to_owned(),
                            ));
                            prepared.set(None);
                        }
                    }
                }
            }
        }
    });
    let base_for_create = base_now.clone();
    let create_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(CreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
            base: base_for_create.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let add_line = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read() || held_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            return;
        }
        let mut rows = lines_sig.write();
        if rows.len() < 500 {
            rows.push(LineForm::blank());
        }
        drop(rows);
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
        receipt.set(None);
    });
    let can_prepare = prepared_now.is_none() && receipt_now.is_none() && !busy;
    let retry_access = Callback::new(move |_: ()| {
        let mut r = access_res;
        r.restart();
    });
    let retry_gate = Callback::new(move |_: ()| {
        let mut c = charts_res;
        c.restart();
        let mut p = periods_res;
        p.restart();
        let mut a = access_res;
        a.restart();
    });
    let gate_denied = match (&charts_error, &periods_error) {
        (Some(error), _) if *error == FinanceError::Unauthorized => Some(error),
        (_, Some(error)) if *error == FinanceError::Unauthorized => Some(error),
        _ => None,
    };
    let access_got = access_res.read();
    match (*access_got).as_ref() {
        None => {
            return rsx! {
                section { class: "fin-card", aria_label: "New manual journal",
                    h2 { class: "fin-h2", "New manual journal" }
                    p { class: "fin-muted", "Loading…" }
                }
            };
        }
        Some(Ok(access)) => {
            if let Some(note) = create_perm_note(access) {
                if let Some(error) = gate_denied {
                    return rsx! {
                        section { class: "fin-card", aria_label: "New manual journal",
                            h2 { class: "fin-h2", "New manual journal" }
                            {fail_block(error, retry_gate)}
                        }
                    };
                }
                return rsx! {
                    section { class: "fin-card", aria_label: "New manual journal",
                        h2 { class: "fin-h2", "New manual journal" }
                        p { class: "fin-muted", "{note}" }
                    }
                };
            }
        }
        Some(Err(error)) => {
            return rsx! {
                section { class: "fin-card", aria_label: "New manual journal",
                    h2 { class: "fin-h2", "New manual journal" }
                    {fail_block(error, retry_access)}
                }
            };
        }
    }
    rsx! {
        section { class: "fin-card", aria_label: "New manual journal",
            h2 { class: "fin-h2", "New manual journal" }
            p { class: "fin-muted", "Prepare a balanced draft, check the totals, then create it. The server checks your finance.write permission." }
            label { class: "fin-label", r#for: "fin-chart", "Chart" }
            if charts_waiting {
                p { class: "fin-muted", "Loading charts…" }
            }
            if let Some(error) = &charts_error {
                {fail_block(error, retry_charts)}
            }
            if !charts_waiting && charts_error.is_none() {
                if charts_now.is_empty() {
                    p { class: "fin-muted", "No active chart is available in this workspace." }
                } else {
                    select {
                        id: "fin-chart",
                        class: "fin-select",
                        value: "{effective_chart}",
                        disabled: locked,
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            {
                                let mut rows = lines_sig.write();
                                for row in rows.iter_mut() {
                                    row.account_id = String::new();
                                }
                            }
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None); receipt.set(None);
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}",
                                if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                            }
                        }
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-period", "Period" }
                    if periods_waiting {
                        p { class: "fin-muted", "Loading periods…" }
                    }
                    if let Some(error) = &periods_error {
                        {fail_block(error, retry_periods)}
                    }
                    if !periods_waiting && periods_error.is_none() {
                        if periods_now.is_empty() {
                            p { class: "fin-muted", "No open period is available in this workspace." }
                        } else {
                            select {
                                id: "fin-period",
                                class: "fin-select",
                                value: "{period_now}",
                                disabled: locked,
                                onchange: move |event| {
                                    period_sel.set(event.value());
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None); receipt.set(None);
                                },
                                option { value: "", "Choose a period" }
                                for period in periods_now.clone() {
                                    option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                                }
                            }
                        }
                    }
                }
                div {
                    label { class: "fin-label", r#for: "fin-entry-date", "Entry date" }
                    input {
                        id: "fin-entry-date",
                        class: "fin-input",
                        r#type: "date",
                        value: "{entry_now}",
                        disabled: locked,
                        oninput: move |event| {
                            entry_date.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None); receipt.set(None);
                        },
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-currency", "Currency" }
                    input {
                        id: "fin-currency",
                        class: "fin-input",
                        value: "{currency_typed}",
                        placeholder: "{base_now}",
                        disabled: locked,
                        oninput: move |event| {
                            currency_in.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None); receipt.set(None);
                        },
                    }
                    p { class: "fin-muted", "Leave empty to use {base_now}." }
                }
                if foreign {
                    div {
                        label { class: "fin-label", r#for: "fin-fx", "Exchange rate ({base_now} per {currency_now})" }
                        input {
                            id: "fin-fx",
                            class: "fin-input",
                            inputmode: "decimal",
                            value: "{fx_now}",
                            placeholder: "For example 31.25",
                            disabled: locked,
                            oninput: move |event| {
                                fx_in.set(event.value());
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                                notice.set(None); receipt.set(None);
                            },
                        }
                    }
                }
            }
            label { class: "fin-label", r#for: "fin-memo", "Memo" }
            input {
                id: "fin-memo",
                class: "fin-input",
                value: "{memo_now}",
                disabled: locked,
                oninput: move |event| {
                    memo_in.set(event.value());
                    prepared.set(None);
                    prep_error.set(None);
                    failed.set(None);
                    notice.set(None); receipt.set(None);
                },
            }
            if accounts_waiting && !effective_chart.is_empty() {
                p { class: "fin-muted", "Loading accounts…" }
            }
            if let Some(error) = &accounts_error {
                {fail_block(error, retry_accounts)}
            }
            if !accounts_waiting && accounts_error.is_none() && !effective_chart.is_empty() && accounts_now.is_empty() {
                p { class: "fin-muted", "No active accounts are available in this chart." }
            }
            for (index, line) in lines_now.clone().iter().enumerate() {
                div { class: "fin-line", key: "{index}",
                    div { class: "fin-line-head",
                        span { class: "fin-line-title", "Line {index + 1}" }
                        button {
                            class: "fin-remove",
                            disabled: locked || lines_now.len() <= 2,
                            aria_label: "Remove line {index + 1}",
                            onclick: move |_| {
                                {
                                    let mut rows = lines_sig.write();
                                    if index < rows.len() {
                                        rows.remove(index);
                                    }
                                }
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                                notice.set(None); receipt.set(None);
                            },
                            "Remove"
                        }
                    }
                    label { class: "fin-label", r#for: "fin-line-account-{index}", "Account" }
                    select {
                        id: "fin-line-account-{index}",
                        class: "fin-select",
                        value: "{line.account_id}",
                        disabled: locked || accounts_waiting,
                        onchange: move |event| {
                            {
                                let mut rows = lines_sig.write();
                                if let Some(row) = rows.get_mut(index) {
                                    row.account_id = event.value();
                                }
                            }
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None); receipt.set(None);
                        },
                        option { value: "", "Choose an account" }
                        for account in accounts_now.clone() {
                            option { key: "{account.id}", value: "{account.id}",
                                if account.code.is_empty() && account.name.is_empty() { "{account.id}" }
                                else if account.code.is_empty() { "{account.name}" }
                                else if account.name.is_empty() { "{account.code}" }
                                else { "{account.code} · {account.name}" }
                            }
                        }
                    }
                    div { class: "fin-line-grid",
                        div {
                            label { class: "fin-label", r#for: "fin-line-desc-{index}", "Description" }
                            input {
                                id: "fin-line-desc-{index}",
                                class: "fin-input",
                                value: "{line.description}",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.description = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None); receipt.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-line-debit-{index}", "Debit ({currency_now})" }
                            input {
                                id: "fin-line-debit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.debit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.debit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None); receipt.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-line-credit-{index}", "Credit ({currency_now})" }
                            input {
                                id: "fin-line-credit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.credit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.credit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None); receipt.set(None);
                                },
                                onkeydown: move |event| {
                                    if event.key() == Key::Named(NamedKey::Enter) && can_prepare {
                                        event.prevent_default();
                                        prepare_cb.call(());
                                    }
                                },
                            }
                        }
                        div {}
                    }
                }
            }
            button {
                class: "fin-btn fin-btn-ghost",
                disabled: locked || lines_now.len() >= 500,
                onclick: move |_| add_line.call(()),
                "Add line"
            }
            if let Some((debit, credit)) = totals {
                if debit > 0 && debit == credit {
                    p { class: "fin-balance-ok", role: "status", aria_live: "polite", "Debits and credits balance at {money(debit, &currency_now)}." }
                } else {
                    p { class: "fin-totals", aria_live: "polite", "Debits {money(debit, &currency_now)} · Credits {money(credit, &currency_now)}" }
                }
            } else {
                p { class: "fin-muted", "Amounts use at most two decimal places." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if prepared_now.is_none() {
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn",
                        disabled: busy,
                        onclick: move |_| prepare_cb.call(()),
                        "Prepare journal"
                    }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending journal create request…" }
            }
            if let Some(message) = &notice_now {
                p { class: "fin-balance-ok", role: "status", "{message}" }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Journal created" }
                    p { class: "fin-balance-ok", role: "status", "{created_notice(&current_receipt.created, &current_receipt.input.currency)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{current_receipt.created.number}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.created.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.created.version}" } }
                        div { class: "fin-field", dt { "Total debit" } dd { "{money(current_receipt.created.debit_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Total credit" } dd { "{money(current_receipt.created.credit_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Book currency" } dd { "{current_receipt.created.base_currency}" } }
                        if let Some(rate) = &current_receipt.input.fx_rate {
                            if !rate.trim().is_empty() {
                                div { class: "fin-field", dt { "Exchange rate as entered" } dd { "{rate.trim()} {current_receipt.created.base_currency} per {current_receipt.input.currency}" } }
                            }
                        }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the journal record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The journal was created, but its record could not be re-read ({error_line(error)}). Check the journal list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The journal was created, but it could not be found on re-read. Check the journal list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_create(&current_receipt.created, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the journal record matches the confirmed amounts exactly." }
                                JournalDetailView { detail: found.clone() }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Check the journal list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
            if let Some(current) = &prepared_now {
                if let Some((debit, credit)) = draft_totals(&current.input.lines) {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared journal" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Chart" } dd { "{current.input.chart_id}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.entry_date}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.currency}" } }
                            div { class: "fin-field", dt { "Lines" } dd { "{current.input.lines.len()}" } }
                            div { class: "fin-field", dt { "Total debit" } dd { "{money(debit, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Total credit" } dd { "{money(credit, &current.input.currency)}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this prepared draft. Editing any field discards this draft — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| create_cb.call(()),
                                if busy { "Creating…" } else { "Create journal" }
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this journal, so none was created. Try again resends exactly this journal under the same reference; editing any field discards this draft." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| create_cb.call(()),
                                            "Try again"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedEdit {
    input: JournalDraftInput,
    reason: String,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EditAttempt {
    id: String,
    key: String,
    input: JournalDraftInput,
    reason: String,
    expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CorrectionReceipt {
    edited: EditedJournal,
    input: JournalDraftInput,
    reason: String,
}

fn held_edit_uncertain(
    held: Option<&PreparedEdit>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_edit_line(held: &PreparedEdit) -> String {
    let total = draft_totals(&held.input.lines)
        .map(|(debit, _)| money(debit, &held.input.currency))
        .unwrap_or_else(|| held.input.currency.clone());
    format!(
        "Result unknown: this correction may already have applied. Try again resends exactly this correction (total {total}) under the same reference, so it cannot apply twice. Terms are locked until this resolves — reopen this journal to see whether it landed before changing anything."
    )
}

#[derive(Clone)]
struct CorrectionPort(Arc<dyn FinancePort>);

impl PartialEq for CorrectionPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn JournalCorrectionView(
    port: CorrectionPort,
    detail: JournalDetail,
    done: Callback<()>,
) -> Element {
    match edit_basis(&detail).filter(|_| can_correct(&detail)) {
        Some(basis) => JournalCorrectionForm(port.0, detail, basis, done),
        None => match correct_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        },
    }
}

#[allow(non_snake_case)]
fn JournalCorrectionForm(
    port: Arc<dyn FinancePort>,
    detail: JournalDetail,
    basis: EditBasis,
    done: Callback<()>,
) -> Element {
    let journal_id = detail.journal.id.clone();
    let journal_number = detail.journal.number.clone();
    let initial_memo = detail.journal.memo.clone();
    let initial_lines = if detail.lines.is_empty() {
        vec![LineForm::blank(), LineForm::blank()]
    } else {
        detail
            .lines
            .iter()
            .map(|line| LineForm {
                account_id: line.account_id.clone(),
                description: line.description.clone(),
                debit: if line.debit_minor > 0 {
                    minor_text(line.debit_minor)
                } else {
                    String::new()
                },
                credit: if line.credit_minor > 0 {
                    minor_text(line.credit_minor)
                } else {
                    String::new()
                },
            })
            .collect()
    };
    let first = port.clone();
    let periods_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_periods().await }
    });
    let second = port.clone();
    let accounts_chart = basis.chart_id.clone();
    let accounts_res = use_resource(move || {
        let p = second.clone();
        let chart = accounts_chart.clone();
        async move { p.list_accounts(&chart).await }
    });
    let mut period_sel = use_signal(|| basis.period_id.clone());
    let mut entry_date = use_signal(|| basis.entry_date.clone());
    let mut memo_in = use_signal(|| initial_memo.clone());
    let mut lines_sig = use_signal(|| initial_lines);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedEdit>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<EditAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<CorrectionReceipt>);
    let edit_port = port.clone();
    let edit_res = use_resource(move || {
        let p = edit_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.edit_journal(&a.id, &a.input, a.expected_version, &a.reason, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*edit_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(edited) => {
                latched_uncertain.set(false);
                receipt.set(Some(CorrectionReceipt {
                    edited,
                    input: current.input.clone(),
                    reason: current.reason.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_journal_detail(&found.edited.id).await),
                None => None,
            }
        }
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let period_now = period_sel.read().clone();
    let entry_now = entry_date.read().clone();
    let memo_now = memo_in.read().clone();
    let reason_now = reason_in.read().clone();
    let lines_now = lines_sig.read().clone();
    let totals = form_totals(&lines_now);
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_total = receipt_now
        .as_ref()
        .and_then(|found| draft_totals(&found.input.lines))
        .map(|(debit, _)| debit);
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = prepared_now.is_some()
        && (*latched_uncertain.read()
            || held_edit_uncertain(prepared_now.as_ref(), failed_now.as_ref()));
    let locked = busy || uncertain || receipt_now.is_some();
    let accounts_known: Vec<String> = accounts_now
        .iter()
        .map(|account| account.id.clone())
        .collect();
    let basis_chart = basis.chart_id.clone();
    let basis_currency = basis.currency.clone();
    let basis_version = basis.version;
    let periods_for_prepare = periods_now.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read()
                || held_edit_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            if let Some(held_item) = &held_now {
                prep_error.set(Some(uncertain_edit_line(held_item)));
            }
            return;
        }
        let built = build_journal_draft(
            &basis_chart,
            &period_sel.read().clone(),
            &entry_date.read().clone(),
            &basis_currency,
            "",
            &memo_in.read().clone(),
            &basis_currency,
            &lines_sig.read().clone(),
        );
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                let reason_v = reason_in.read().clone();
                if let Err(message) = validate_journal_edit(
                    &input,
                    &basis_chart,
                    &basis_currency,
                    &reason_v,
                    basis_version,
                ) {
                    prep_error.set(Some(message));
                    prepared.set(None);
                } else if let Some(message) =
                    period_date_block(&periods_for_prepare, &input.period_id, &input.entry_date)
                {
                    prep_error.set(Some(message));
                    prepared.set(None);
                } else if input
                    .lines
                    .iter()
                    .any(|line| !accounts_known.contains(&line.account_id))
                {
                    prep_error.set(Some(
                        "Choose an active account in this chart for every line.".to_owned(),
                    ));
                    prepared.set(None);
                } else {
                    match erpx_client::new_intent_nonce().and_then(|nonce| edit_key(&nonce)) {
                        Some(key) => {
                            prepared.set(Some(PreparedEdit {
                                input,
                                reason: reason_v.trim().to_owned(),
                                key,
                            }));
                            prep_error.set(None);
                            failed.set(None);
                        }
                        None => {
                            prep_error.set(Some(
                                "A secure reference is unavailable — reload the page, then try again."
                                    .to_owned(),
                            ));
                            prepared.set(None);
                        }
                    }
                }
            }
        }
    });
    let submit_id = journal_id.clone();
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(EditAttempt {
            id: submit_id.clone(),
            key: current.key.clone(),
            input: current.input.clone(),
            reason: current.reason.clone(),
            expected_version: basis_version,
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let add_line = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read()
                || held_edit_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            return;
        }
        let mut rows = lines_sig.write();
        if rows.len() < 500 {
            rows.push(LineForm::blank());
        }
        drop(rows);
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let can_prepare = prepared_now.is_none() && receipt_now.is_none() && !busy;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Correct this draft journal" }
            p { class: "fin-muted", "Correcting replaces the period, entry date, memo and lines of this draft. The chart ({basis.chart_id}) and currency ({basis.currency}) stay the same, and the server checks the current version ({basis.version}) and your permission." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This journal was corrected below. Reopen it to correct it again." }
            }
            label { class: "fin-label", r#for: "fin-edit-period", "Period" }
            if periods_waiting {
                p { class: "fin-muted", "Loading periods…" }
            }
            if let Some(error) = &periods_error {
                {fail_block(error, retry_periods)}
            }
            if !periods_waiting && periods_error.is_none() {
                select {
                    id: "fin-edit-period",
                    class: "fin-select",
                    value: "{period_now}",
                    disabled: locked,
                    onchange: move |event| {
                        period_sel.set(event.value());
                        prepared.set(None);
                        prep_error.set(None);
                        failed.set(None);
                    },
                    if !periods_now.iter().any(|period| period.id == period_now) {
                        option { value: "{basis.period_id}", "{basis.period_id} (recorded period)" }
                    }
                    for period in periods_now.clone() {
                        option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-edit-entry-date", "Entry date" }
                    input {
                        id: "fin-edit-entry-date",
                        class: "fin-input",
                        r#type: "date",
                        value: "{entry_now}",
                        disabled: locked,
                        oninput: move |event| {
                            entry_date.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                        },
                    }
                }
                div {
                    label { class: "fin-label", r#for: "fin-edit-reason", "Correction reason" }
                    input {
                        id: "fin-edit-reason",
                        class: "fin-input",
                        value: "{reason_now}",
                        disabled: locked,
                        oninput: move |event| {
                            reason_in.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                        },
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) && can_prepare {
                                event.prevent_default();
                                prepare_cb.call(());
                            }
                        },
                    }
                    p { class: "fin-muted", "Why are you correcting this journal? At least 10 characters." }
                }
            }
            label { class: "fin-label", r#for: "fin-edit-memo", "Memo" }
            input {
                id: "fin-edit-memo",
                class: "fin-input",
                value: "{memo_now}",
                disabled: locked,
                oninput: move |event| {
                    memo_in.set(event.value());
                    prepared.set(None);
                    prep_error.set(None);
                    failed.set(None);
                },
            }
            if accounts_waiting {
                p { class: "fin-muted", "Loading accounts…" }
            }
            if let Some(error) = &accounts_error {
                {fail_block(error, retry_accounts)}
            }
            if !accounts_waiting && accounts_error.is_none() && accounts_now.is_empty() {
                p { class: "fin-muted", "No active accounts are available in this chart." }
            }
            for (index, line) in lines_now.clone().iter().enumerate() {
                div { class: "fin-line", key: "{index}",
                    div { class: "fin-line-head",
                        span { class: "fin-line-title", "Line {index + 1}" }
                        button {
                            class: "fin-remove",
                            disabled: locked || lines_now.len() <= 2,
                            aria_label: "Remove line {index + 1}",
                            onclick: move |_| {
                                {
                                    let mut rows = lines_sig.write();
                                    if index < rows.len() {
                                        rows.remove(index);
                                    }
                                }
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                            },
                            "Remove"
                        }
                    }
                    label { class: "fin-label", r#for: "fin-edit-line-account-{index}", "Account" }
                    select {
                        id: "fin-edit-line-account-{index}",
                        class: "fin-select",
                        value: "{line.account_id}",
                        disabled: locked || accounts_waiting,
                        onchange: move |event| {
                            {
                                let mut rows = lines_sig.write();
                                if let Some(row) = rows.get_mut(index) {
                                    row.account_id = event.value();
                                }
                            }
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                        },
                        option { value: "", "Choose an account" }
                        for account in accounts_now.clone() {
                            option { key: "{account.id}", value: "{account.id}",
                                if account.code.is_empty() && account.name.is_empty() { "{account.id}" }
                                else if account.code.is_empty() { "{account.name}" }
                                else if account.name.is_empty() { "{account.code}" }
                                else { "{account.code} · {account.name}" }
                            }
                        }
                    }
                    div { class: "fin-line-grid",
                        div {
                            label { class: "fin-label", r#for: "fin-edit-line-desc-{index}", "Description" }
                            input {
                                id: "fin-edit-line-desc-{index}",
                                class: "fin-input",
                                value: "{line.description}",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.description = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-edit-line-debit-{index}", "Debit ({basis.currency})" }
                            input {
                                id: "fin-edit-line-debit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.debit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.debit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-edit-line-credit-{index}", "Credit ({basis.currency})" }
                            input {
                                id: "fin-edit-line-credit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.credit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.credit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                },
                            }
                        }
                        div {}
                    }
                }
            }
            button {
                class: "fin-btn fin-btn-ghost",
                disabled: locked || lines_now.len() >= 500,
                onclick: move |_| add_line.call(()),
                "Add line"
            }
            if let Some((debit, credit)) = totals {
                if debit > 0 && debit == credit {
                    p { class: "fin-balance-ok", role: "status", aria_live: "polite", "Debits and credits balance at {money(debit, &basis.currency)}." }
                } else {
                    p { class: "fin-totals", aria_live: "polite", "Debits {money(debit, &basis.currency)} · Credits {money(credit, &basis.currency)}" }
                }
            } else {
                p { class: "fin-muted", "Amounts use at most two decimal places." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if prepared_now.is_none() && receipt_now.is_none() {
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn",
                        disabled: busy,
                        onclick: move |_| prepare_cb.call(()),
                        "Prepare correction"
                    }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending correction request…" }
            }
            if let Some(current) = &prepared_now {
                if let Some((debit, credit)) = draft_totals(&current.input.lines) {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared correction" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.entry_date}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.currency}" } }
                            div { class: "fin-field", dt { "Lines" } dd { "{current.input.lines.len()}" } }
                            div { class: "fin-field", dt { "Total debit" } dd { "{money(debit, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Total credit" } dd { "{money(credit, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{basis.version}" } }
                        }
                        p { class: "fin-muted", "Correcting uses the secure reference held for this prepared correction. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Correcting…" } else { "Correct journal" }
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_edit_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this correction, so the draft is unchanged. Try again resends exactly this correction under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Correction confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{correction_receipt_line(&current_receipt.edited, &journal_number, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{journal_number}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.edited.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.edited.version}" } }
                        if let Some(total) = receipt_total {
                            div { class: "fin-field", dt { "Total debit" } dd { "{money(total, &current_receipt.input.currency)}" } }
                            div { class: "fin-field", dt { "Total credit" } dd { "{money(total, &current_receipt.input.currency)}" } }
                        }
                        div { class: "fin-field", dt { "Reason" } dd { "{current_receipt.reason}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the journal record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The correction was confirmed, but its record could not be re-read ({error_line(error)}). Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The correction was confirmed, but the journal could not be found on re-read. Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_correction(&current_receipt.edited, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the journal record matches the corrected amounts exactly." }
                                JournalDetailView { detail: found.clone() }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this journal before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct ReversalPort(Arc<dyn FinancePort>);

impl PartialEq for ReversalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn JournalReversalView(port: ReversalPort, detail: JournalDetail, done: Callback<()>) -> Element {
    match reverse_basis(&detail).filter(|_| can_reverse(&detail)) {
        Some(basis) => JournalReversalForm(port.0, detail, basis, done),
        None => match reverse_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        },
    }
}

#[allow(non_snake_case)]
fn JournalReversalForm(
    port: Arc<dyn FinancePort>,
    detail: JournalDetail,
    basis: ReverseBasis,
    done: Callback<()>,
) -> Element {
    let journal_number = detail.journal.number.clone();
    let first = port.clone();
    let periods_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_periods().await }
    });
    let mut period_sel = use_signal(String::new);
    let mut entry_date = use_signal(|| basis.entry_date.clone());
    let mut memo_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedReverse>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ReverseAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ReverseReceipt>);
    let reverse_port = port.clone();
    let reverse_res = use_resource(move || {
        let p = reverse_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.reverse_journal(
                        &a.input.journal_id,
                        a.input.expected_version,
                        &a.input.period_id,
                        &a.input.entry_date,
                        a.input.memo.as_deref().unwrap_or(""),
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*reverse_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(reversed) => {
                latched_uncertain.set(false);
                receipt.set(Some(ReverseReceipt {
                    reversed,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => {
                    let result = async {
                        let original = p
                            .get_journal_detail(&found.reversed.reversed_journal_id)
                            .await?;
                        let reversal = p
                            .get_journal_detail(&found.reversed.reversal_journal_id)
                            .await?;
                        Ok::<_, FinanceError>((original, reversal))
                    }
                    .await;
                    Some(result)
                }
                None => None,
            }
        }
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let period_now = period_sel.read().clone();
    let entry_now = entry_date.read().clone();
    let memo_now = memo_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = prepared_now.is_some()
        && (*latched_uncertain.read()
            || held_reverse_uncertain(prepared_now.as_ref(), failed_now.as_ref()));
    let locked = busy || uncertain || receipt_now.is_some();
    let can_prepare = prepared_now.is_none() && receipt_now.is_none();
    let detail_prep = detail.clone();
    let periods_known = periods_now.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read()
                || held_reverse_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            if let Some(held_item) = &held_now {
                prep_error.set(Some(uncertain_reverse_line(held_item)));
            }
            return;
        }
        let built = build_reverse(
            &detail_prep,
            &periods_known,
            &period_sel.read().clone(),
            &entry_date.read().clone(),
            &memo_in.read().clone(),
        );
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| reverse_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedReverse { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(ReverseAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Reverse this posted journal" }
            p { class: "fin-muted", "Reversing posts a new journal with every line inverted exactly as recorded — debits become credits and credits become debits, with no retranslation. The original journal ({journal_number}, version {basis.version}, total {money(detail.debit_total, &basis.currency)}) is marked reversed. Choose the open period and entry date for the reversal journal; the server checks your permission." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This journal was reversed below. Reopen it to see its current record." }
            }
            label { class: "fin-label", r#for: "fin-reverse-period", "Reversal period" }
            if periods_waiting {
                p { class: "fin-muted", "Loading periods…" }
            }
            if let Some(error) = &periods_error {
                {fail_block(error, retry_periods)}
            }
            if !periods_waiting && periods_error.is_none() {
                select {
                    id: "fin-reverse-period",
                    class: "fin-select",
                    value: "{period_now}",
                    disabled: locked,
                    onchange: move |event| {
                        period_sel.set(event.value());
                        prepared.set(None);
                        prep_error.set(None);
                        failed.set(None);
                    },
                    option { value: "", "Choose an open period" }
                    for period in periods_now.clone() {
                        option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-reverse-entry-date", "Reversal entry date" }
                    input {
                        id: "fin-reverse-entry-date",
                        class: "fin-input",
                        r#type: "date",
                        value: "{entry_now}",
                        disabled: locked,
                        oninput: move |event| {
                            entry_date.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                        },
                    }
                }
                div {
                    label { class: "fin-label", r#for: "fin-reverse-memo", "Memo (optional)" }
                    input {
                        id: "fin-reverse-memo",
                        class: "fin-input",
                        value: "{memo_now}",
                        disabled: locked,
                        oninput: move |event| {
                            memo_in.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                        },
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) && can_prepare {
                                event.prevent_default();
                                prepare_cb.call(());
                            }
                        },
                    }
                    p { class: "fin-muted", "Left blank, the server records “Reversal of {journal_number}”." }
                }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if prepared_now.is_none() && receipt_now.is_none() {
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn",
                        disabled: busy || periods_waiting || periods_error.is_some(),
                        onclick: move |_| prepare_cb.call(()),
                        "Prepare reversal"
                    }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending reversal request…" }
            }
            if let Some(current) = &prepared_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Prepared reversal" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Journal" } dd { "{journal_number}" } }
                        div { class: "fin-field", dt { "Reversal period" } dd { "{current.input.period_id}" } }
                        div { class: "fin-field", dt { "Reversal entry date" } dd { "{current.input.entry_date}" } }
                        div { class: "fin-field", dt { "Memo" } dd { if let Some(memo) = &current.input.memo { "{memo}" } else { "Reversal of {journal_number}" } } }
                        div { class: "fin-field", dt { "Total debit" } dd { "{money(current.input.debit_minor, &current.input.currency)}" } }
                        div { class: "fin-field", dt { "Total credit" } dd { "{money(current.input.debit_minor, &current.input.currency)}" } }
                        div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                    }
                    p { class: "fin-muted", "Reversing uses the secure reference held for this prepared reversal. Editing any field discards it — prepare again to mint a new reference." }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy,
                            onclick: move |_| submit_cb.call(()),
                            if busy { "Reversing…" } else { "Reverse journal" }
                        }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if *failed_key == current.key {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                if uncertain {
                                    p { class: "fin-muted", "{uncertain_reverse_line(current)}" }
                                } else {
                                    p { class: "fin-muted", "The server rejected this reversal, so the journal is unchanged. Try again resends exactly this reversal under the same reference; editing any field discards it." }
                                }
                                div { class: "fin-void-actions",
                                    button {
                                        class: "fin-btn fin-btn-ghost",
                                        disabled: busy,
                                        onclick: move |_| submit_cb.call(()),
                                        "Try again"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Reversal confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{reverse_notice(&current_receipt.reversed, &journal_number, current_receipt.input.debit_minor, &current_receipt.input.currency)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{journal_number}" } }
                        div { class: "fin-field", dt { "Reversal journal" } dd { "{current_receipt.reversed.reversal_journal_id}" } }
                        div { class: "fin-field", dt { "Total debit" } dd { "{money(current_receipt.input.debit_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Total credit" } dd { "{money(current_receipt.input.debit_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Reversal period" } dd { "{current_receipt.input.period_id}" } }
                        div { class: "fin-field", dt { "Reversal entry date" } dd { "{current_receipt.input.entry_date}" } }
                        div { class: "fin-field", dt { "Memo" } dd { if let Some(memo) = &current_receipt.input.memo { "{memo}" } else { "Reversal of {journal_number}" } } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the journal records…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The reversal was confirmed, but its records could not be re-read ({error_line(error)}). Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok((None, _)))) | Some(Some(Ok((_, None)))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The reversal was confirmed, but a journal could not be found on re-read. Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok((Some(original_found), Some(reversal_found))))) => match confirm_reverse(&current_receipt.reversed, &current_receipt.input, original_found, reversal_found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the original journal is reversed and the reversal journal carries the exact inverse lines." }
                                JournalDetailView { detail: reversal_found.clone() }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this journal before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct PostPort(Arc<dyn FinancePort>);

impl PartialEq for PostPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn JournalPostView(port: PostPort, detail: JournalDetail, done: Callback<()>) -> Element {
    match post_basis(&detail).filter(|_| can_post(&detail)) {
        Some(basis) => JournalPostForm(port.0, detail, basis, done),
        None => match post_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        },
    }
}

#[allow(non_snake_case)]
fn JournalPostForm(
    port: Arc<dyn FinancePort>,
    detail: JournalDetail,
    basis: PostBasis,
    done: Callback<()>,
) -> Element {
    let journal_number = detail.journal.number.clone();
    let journal_state = detail.journal.state.clone();
    let basis_version = basis.version;
    let total_text = money(detail.debit_total, &basis.currency);
    let line_count = detail.lines.len();
    let debit_text = money(detail.debit_total, &basis.currency);
    let credit_text = money(detail.credit_total, &basis.currency);
    let posting_key = post_command_key(&detail.journal.id, basis.version);
    let draft_now = build_post(&detail).ok();
    let mut asking = use_signal(|| false);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PostAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PostReceipt>);
    let post_port = port.clone();
    let post_res = use_resource(move || {
        let p = post_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.post_journal(&a.input.journal_id, a.input.expected_version, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*post_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(posted) => {
                latched_uncertain.set(false);
                receipt.set(Some(PostReceipt {
                    posted,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                asking.set(false);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_journal_detail(&found.posted.id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_submit = detail.clone();
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        match build_post(&detail_submit) {
            Err(message) => {
                prep_error.set(Some(message));
            }
            Ok(input) => {
                let key = post_command_key(&input.journal_id, input.expected_version);
                attempt.set(Some(PostAttempt { key, input }));
                let next_tick = tick.read().saturating_add(1);
                tick.set(next_tick);
                failed.set(None);
                prep_error.set(None);
            }
        }
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        asking.set(false);
        prep_error.set(None);
        done.call(());
    });
    let asking_now = *asking.read();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain =
        *latched_uncertain.read() || held_post_uncertain(&posting_key, failed_now.as_ref());
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Post this journal" }
            p { class: "fin-muted", "Posting moves this {journal_state} journal (version {basis_version}, total {total_text}) to posted with its lines exactly as recorded. It requires finance.write and finance.approve, and the poster must be a different person from the creator — the server re-checks your current permission and refuses if the period no longer accepts the entry date, an account is inactive, or the journal changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This journal was posted below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if !asking_now && receipt_now.is_none() {
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn",
                        disabled: busy,
                        onclick: move |_| asking.set(true),
                        "Post journal"
                    }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending posting request…" }
            }
            if asking_now && receipt_now.is_none() {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Review posting" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Journal" } dd { "{journal_number}" } }
                        div { class: "fin-field", dt { "Entry date" } dd { "{basis.entry_date}" } }
                        div { class: "fin-field", dt { "Version to post" } dd { "{basis_version}" } }
                        div { class: "fin-field", dt { "Total debit" } dd { "{debit_text}" } }
                        div { class: "fin-field", dt { "Total credit" } dd { "{credit_text}" } }
                        div { class: "fin-field", dt { "Lines" } dd { "{line_count}" } }
                    }
                    p { class: "fin-muted", "Posting uses the secure reference for this journal version. If the outcome is unknown, trying again resends the same posting under the same reference, so it cannot post twice." }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy,
                            onclick: move |_| submit_cb.call(()),
                            if busy { "Posting…" } else { "Post journal" }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy,
                            onclick: move |_| asking.set(false),
                            "Not yet"
                        }
                    }
                    if let Some((failed_key, error)) = &failed_now {
                        if *failed_key == posting_key {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                if uncertain {
                                    if let Some(draft) = &draft_now {
                                        p { class: "fin-muted", "{uncertain_post_line(draft)}" }
                                    }
                                } else {
                                    p { class: "fin-muted", "The server rejected this posting, so the journal is unchanged. Try again resends exactly this posting under the same reference; refresh the journal if its version changed." }
                                }
                                div { class: "fin-void-actions",
                                    button {
                                        class: "fin-btn fin-btn-ghost",
                                        disabled: busy,
                                        onclick: move |_| submit_cb.call(()),
                                        "Try again"
                                    }
                                    button {
                                        class: "fin-btn fin-btn-ghost",
                                        disabled: busy,
                                        onclick: move |_| refresh_cb.call(()),
                                        "Refresh journal"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Posting confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{post_notice(&current_receipt.posted, &journal_number, current_receipt.input.debit_minor, &current_receipt.input.currency)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{journal_number}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.posted.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.posted.version}" } }
                        div { class: "fin-field", dt { "Entry date" } dd { "{current_receipt.input.entry_date}" } }
                        div { class: "fin-field", dt { "Total debit" } dd { "{money(current_receipt.input.debit_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Total credit" } dd { "{money(current_receipt.input.credit_minor, &current_receipt.input.currency)}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the journal record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The posting was confirmed, but its record could not be re-read ({error_line(error)}). Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The posting was confirmed, but the journal could not be found on re-read. Reopen this journal before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_post(&current_receipt.posted, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the journal record is posted at the confirmed version with the exact lines." }
                                JournalDetailView { detail: found.clone() }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this journal before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn BankReconcileForm(port: Arc<dyn FinancePort>) -> Element {
    let mut list_tick = use_signal(|| 0u64);
    let mut picked = use_signal(|| None::<String>);
    let mut candidate_sel = use_signal(String::new);
    let mut proof_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedReconcile>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ReconcileAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ReconcileReceipt>);
    let mut page_cursor = use_signal(|| None::<String>);
    let mut cursor_ready = use_signal(|| false);
    let mut more_items = use_signal(Vec::<BankTransaction>::new);
    let mut more_req = use_signal(|| None::<String>);
    let mut more_tick = use_signal(|| 0u64);
    let mut more_error = use_signal(|| None::<FinanceError>);
    let first = port.clone();
    let list_res = use_resource(move || {
        let p = first.clone();
        async move {
            let _run = list_tick.read();
            p.list_bank_transactions(None).await
        }
    });
    use_effect(move || {
        if *cursor_ready.read() {
            return;
        }
        if let Some(Ok(page)) = &*list_res.read() {
            let next = page.next_cursor.clone();
            page_cursor.set(next);
            cursor_ready.set(true);
        }
    });
    let more_port = port.clone();
    let more_res = use_resource(move || {
        let p = more_port.clone();
        async move {
            let _run = more_tick.read();
            match more_req.read().clone() {
                Some(cursor) => Some((
                    cursor.clone(),
                    p.list_bank_transactions(Some(&cursor)).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = more_req.read().clone() else {
            return;
        };
        let outcome = (*more_res.read()).clone().flatten();
        let Some((came_cursor, result)) = outcome else {
            return;
        };
        if came_cursor != current {
            return;
        }
        more_req.set(None);
        match result {
            Ok(page) => {
                let mut seen: Vec<String> = Vec::new();
                if let Some(Ok(first_page)) = &*list_res.read() {
                    seen.extend(first_page.items.iter().map(|txn| txn.id.clone()));
                }
                seen.extend(more_items.read().iter().map(|txn| txn.id.clone()));
                let mut merged = more_items.read().clone();
                for item in page.items {
                    if !seen.contains(&item.id) {
                        seen.push(item.id.clone());
                        merged.push(item);
                    }
                }
                more_items.set(merged);
                page_cursor.set(page.next_cursor);
                more_error.set(None);
            }
            Err(error) => {
                more_error.set(Some(error));
            }
        }
    });
    let cand_port = port.clone();
    let cand_res = use_resource(move || {
        let p = cand_port.clone();
        async move {
            match picked.read().clone() {
                Some(id) => Some(p.get_bank_match(&id).await),
                None => None,
            }
        }
    });
    let rec_port = port.clone();
    let rec_res = use_resource(move || {
        let p = rec_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.reconcile_bank(
                        &a.input.transaction_id,
                        a.input.expected_version,
                        &a.input.matched_id,
                        &a.input.proof,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*rec_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(reconciled) => {
                let confirmed = reconciled.id == current.input.transaction_id
                    && reconciled.matched_id == current.input.matched_id
                    && current.input.expected_version.checked_add(1) == Some(reconciled.version);
                if confirmed {
                    latched_uncertain.set(false);
                    receipt.set(Some(ReconcileReceipt {
                        reconciled,
                        input: current.input.clone(),
                    }));
                    prepared.set(None);
                    failed.set(None);
                    prep_error.set(None);
                    picked.set(None);
                    candidate_sel.set(String::new());
                    proof_in.set(String::new());
                    more_items.set(Vec::new());
                    more_req.set(None);
                    more_error.set(None);
                    page_cursor.set(None);
                    cursor_ready.set(false);
                    let next_tick = list_tick.read().saturating_add(1);
                    list_tick.set(next_tick);
                } else {
                    latched_uncertain.set(true);
                    failed.set(Some((
                        current.key.clone(),
                        FinanceError::Unavailable(
                            "The server confirmation did not match the prepared match, so nothing was shown as matched. Check the bank list, or reload, to see whether it landed before changing anything."
                                .into(),
                        ),
                    )));
                }
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_bank_match(&found.input.transaction_id).await),
                None => None,
            }
        }
    });
    let picked_now = picked.read().clone();
    let candidate_now = candidate_sel.read().clone();
    let proof_now = proof_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = prepared_now.is_some()
        && (*latched_uncertain.read()
            || held_reconcile_uncertain(prepared_now.as_ref(), failed_now.as_ref()));
    let locked = busy || uncertain;
    let can_prepare = prepared_now.is_none();
    let more_busy = more_req.read().is_some();
    let list_got = list_res.read();
    let (first_items, first_cursor, list_error, list_waiting): (
        Vec<BankTransaction>,
        Option<String>,
        Option<FinanceError>,
        bool,
    ) = match view((*list_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), page.next_cursor.clone(), None, false),
        View::Fail(error) => (Vec::new(), None, Some(error.clone()), false),
        View::Wait => (Vec::new(), None, None, true),
    };
    let cursor_now = page_cursor.read().clone().or(first_cursor);
    let more_now = more_items.read().clone();
    let more_error_now = more_error.read().clone();
    let cand_got = cand_res.read();
    let receipt_got = receipt_res.read();
    let retry_list = Callback::new(move |_: ()| {
        more_items.set(Vec::new());
        more_req.set(None);
        more_error.set(None);
        page_cursor.set(None);
        cursor_ready.set(false);
        let next_tick = list_tick.read().saturating_add(1);
        list_tick.set(next_tick);
    });
    let load_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let mut cursor = page_cursor.read().clone();
        if cursor.is_none() {
            if let Some(Ok(page)) = &*list_res.read() {
                cursor = page.next_cursor.clone();
            }
        }
        let Some(cursor) = cursor else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let Some(cursor) = page_cursor.read().clone() else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_candidates = Callback::new(move |_: ()| {
        let mut r = cand_res;
        r.restart();
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read()
                || held_reconcile_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            if let Some(held_item) = &held_now {
                prep_error.set(Some(uncertain_reconcile_line(held_item)));
            }
            return;
        }
        let found = match (*cand_res.read()).clone() {
            Some(Some(Ok(found))) => Some(found),
            _ => None,
        };
        let Some(found) = found else {
            prep_error.set(Some("Choose a bank row first.".into()));
            prepared.set(None);
            return;
        };
        if picked.read().as_deref() != Some(found.selected.id.as_str()) {
            prep_error.set(Some("Choose a bank row first.".into()));
            prepared.set(None);
            return;
        }
        match build_reconcile(
            &found.access,
            &found.selected,
            &found.payments,
            &candidate_sel.read().clone(),
            &proof_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| reconcile_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedReconcile { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(ReconcileAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let all_rows: Vec<Row> = first_items
        .iter()
        .chain(more_now.iter())
        .map(bank_row)
        .collect();
    rsx! {
        div {
            section { class: "fin-card", aria_label: "Bank reconciliation",
                h2 { class: "fin-h2", "Bank reconciliation" }
                p { class: "fin-muted", "Match an unmatched bank row to a released or settled payment. The server checks your finance.approve permission and requires the exact amount, currency and bank account." }
                if list_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !list_waiting && list_error.is_none() && all_rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No unmatched bank rows" }
                        p { class: "fin-muted", "Unmatched statement rows will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in all_rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if picked_now.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if picked_now.as_ref() == Some(&row.id) { "true" } else { "false" },
                            disabled: locked,
                            onclick: move |_| {
                                if attempt.read().is_some() {
                                    return;
                                }
                                picked.set(Some(row.id.clone()));
                                candidate_sel.set(String::new());
                                proof_in.set(String::new());
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                                receipt.set(None);
                            },
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
                if cursor_now.is_some() || more_busy {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: more_busy || locked,
                            onclick: move |_| load_more.call(()),
                            if more_busy { "Loading more bank rows…" } else { "Load more bank rows" }
                        }
                    }
                }
                if let Some(error) = &more_error_now {
                    {fail_block(error, retry_more)}
                }
            }
            if picked_now.is_some() {
                section { class: "fin-card", aria_label: "Bank row match",
                    h2 { class: "fin-h2", "Match bank row" }
                    match (*cand_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", "Loading…" } },
                        Some(None) => rsx! { p { class: "fin-muted", "Loading…" } },
                        Some(Some(Err(error))) => fail_block(error, retry_candidates),
                        Some(Some(Ok(found))) => {
                            let selected = &found.selected;
                            let wrong = picked_now.as_ref() != Some(&selected.id);
                            let perm_note = reconcile_perm_note(&found.access);
                            let note = txn_note(selected).or_else(|| perm_note.clone());
                            let desc = if selected.description.trim().is_empty() {
                                "—".to_owned()
                            } else {
                                selected.description.clone()
                            };
                            let candidate_rows: Vec<(PaymentCandidate, String)> = found
                                .payments
                                .iter()
                                .map(|payment| {
                                    let signed = candidate_signed_minor(payment)
                                        .map(|value| money(value, &payment.currency))
                                        .unwrap_or_default();
                                    let bank = payment.bank_account.clone().unwrap_or_default();
                                    let mut sub = join_bits(&[
                                        &payment.kind,
                                        &payment.payment_date,
                                        &payment.status,
                                        &bank,
                                        &signed,
                                    ]);
                                    if let Some(block) = candidate_block(selected, payment) {
                                        sub = format!("{sub} · {block}");
                                    }
                                    (payment.clone(), sub)
                                })
                                .collect();
                            let prepared_payment = prepared_now.as_ref().map(|held| {
                                found
                                    .payments
                                    .iter()
                                    .find(|payment| payment.id == held.input.matched_id)
                                    .map(|payment| payment.number.clone())
                                    .unwrap_or_else(|| held.input.matched_id.clone())
                            });
                            if wrong {
                                rsx! { p { class: "fin-muted", "Loading…" } }
                            } else {
                                rsx! {
                                    dl { class: "fin-fields",
                                        div { class: "fin-field", dt { "External ID" } dd { "{selected.external_id}" } }
                                        div { class: "fin-field", dt { "Statement" } dd { "{selected.statement_number}" } }
                                        div { class: "fin-field", dt { "Date" } dd { "{selected.transaction_date}" } }
                                        div { class: "fin-field", dt { "Description" } dd { "{desc}" } }
                                        div { class: "fin-field", dt { "Amount" } dd { "{money(selected.amount_minor, &selected.currency)}" } }
                                        div { class: "fin-field", dt { "Match status" } dd { "{selected.match_status}" } }
                                        div { class: "fin-field", dt { "Version" } dd { "{selected.version}" } }
                                    }
                                    if let Some(message) = &note {
                                        p { class: "fin-muted", "{message}" }
                                    }
                                    label { class: "fin-label", "Released payment" }
                                    if candidate_rows.is_empty() {
                                        p { class: "fin-muted", "No released or settled payments are waiting to be matched." }
                                    }
                                    div { class: "fin-rows",
                                        for (entry, sub) in candidate_rows.clone() {
                                            button {
                                                key: "{entry.id}",
                                                class: if candidate_now == entry.id { "fin-row fin-row-active" } else { "fin-row" },
                                                aria_pressed: if candidate_now == entry.id { "true" } else { "false" },
                                                disabled: locked || perm_note.is_some(),
                                                onclick: move |_| {
                                                    if attempt.read().is_some() {
                                                        return;
                                                    }
                                                    candidate_sel.set(entry.id.clone());
                                                    prepared.set(None);
                                                    prep_error.set(None);
                                                    failed.set(None);
                                                },
                                                span {
                                                    span { class: "fin-row-title", "{entry.number}" }
                                                    span { class: "fin-row-sub", "{sub}" }
                                                }
                                                span { class: "fin-row-amount", "{money(entry.amount_minor, &entry.currency)}" }
                                            }
                                        }
                                    }
                                    label { class: "fin-label", r#for: "fin-bank-proof", "Review evidence" }
                                    input {
                                        id: "fin-bank-proof",
                                        class: "fin-input",
                                        value: "{proof_now}",
                                        disabled: locked || perm_note.is_some(),
                                        oninput: move |event| {
                                            proof_in.set(event.value());
                                            prepared.set(None);
                                            prep_error.set(None);
                                            failed.set(None);
                                        },
                                        onkeydown: move |event| {
                                            if event.key() == Key::Named(NamedKey::Enter) && can_prepare {
                                                event.prevent_default();
                                                prepare_cb.call(());
                                            }
                                        },
                                    }
                                    p { class: "fin-muted", "Evidence for this match, for example the statement reference you checked." }
                                    if let Some(message) = &prep_error_now {
                                        p { class: "fin-error", role: "alert", "{message}" }
                                    }
                                    if prepared_now.is_none() {
                                        div { class: "fin-void-actions",
                                            button {
                                                class: "fin-btn",
                                                disabled: busy || locked || perm_note.is_some(),
                                                onclick: move |_| prepare_cb.call(()),
                                                "Prepare match"
                                            }
                                        }
                                    }
                                    if busy {
                                        p { class: "fin-muted", role: "status", aria_live: "polite", "Sending match request…" }
                                    }
                                    if let Some(current) = &prepared_now {
                                        div { class: "fin-void",
                                            p { class: "fin-void-title", "Prepared match" }
                                            dl { class: "fin-fields",
                                                div { class: "fin-field", dt { "Bank row" } dd { "{selected.external_id}" } }
                                                div { class: "fin-field", dt { "Statement" } dd { "{selected.statement_number}" } }
                                                div { class: "fin-field", dt { "Bank amount" } dd { "{money(selected.amount_minor, &selected.currency)}" } }
                                                div { class: "fin-field", dt { "Payment" } dd { "{prepared_payment.clone().unwrap_or_default()}" } }
                                                div { class: "fin-field", dt { "Review evidence" } dd { "{current.input.proof}" } }
                                                div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                                            }
                                            p { class: "fin-muted", "Matching uses the secure reference held for this prepared match. Editing any field discards it — prepare again to mint a new reference." }
                                            div { class: "fin-void-actions",
                                                button {
                                                    class: "fin-btn",
                                                    disabled: busy,
                                                    onclick: move |_| submit_cb.call(()),
                                                    if busy { "Reconciling…" } else { "Reconcile bank row" }
                                                }
                                            }
                                            if let Some((failed_key, error)) = &failed_now {
                                                if *failed_key == current.key {
                                                    div { class: "fin-void-fail",
                                                        p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                                        if uncertain {
                                                            p { class: "fin-muted", "{uncertain_reconcile_line(current)}" }
                                                        } else {
                                                            p { class: "fin-muted", "The server rejected this match, so the bank row is unchanged. Try again resends exactly this match under the same reference; editing any field discards it." }
                                                        }
                                                        div { class: "fin-void-actions",
                                                            button {
                                                                class: "fin-btn fin-btn-ghost",
                                                                disabled: busy,
                                                                onclick: move |_| submit_cb.call(()),
                                                                "Try again"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                section { class: "fin-card", aria_label: "Match confirmed",
                    h2 { class: "fin-h2", "Match confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{reconcile_notice(&current_receipt.reconciled)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Bank row" } dd { "{current_receipt.input.transaction_id}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.reconciled.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.reconciled.version}" } }
                        div { class: "fin-field", dt { "Matched payment" } dd { "{current_receipt.input.matched_id}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the bank record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The match was confirmed, but the bank record could not be re-read ({error_line(error)}). Check the bank list before doing anything else with this row." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_reconcile(&current_receipt.reconciled, &current_receipt.input, &found.selected) {
                            Ok(()) => rsx! { p { class: "fin-balance-ok", role: "status", "Verified — the bank record shows this payment matched." } },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Check the bank list before doing anything else with this row." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn refund_detail(detail: &RefundDetail) -> Element {
    let refund = &detail.refund;
    let beneficiary = match (&refund.beneficiary_name, &refund.beneficiary_account) {
        (Some(name), Some(account)) => format!("{name} · {account}"),
        (Some(name), None) => name.clone(),
        (None, Some(account)) => account.clone(),
        (None, None) => "Not recorded".to_owned(),
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{refund.number}" } }
            div { class: "fin-field", dt { "Counterparty" } dd { "{refund.counterparty}" } }
            div { class: "fin-field", dt { "Amount" } dd { "{money(refund.amount_minor, &refund.currency)}" } }
            div { class: "fin-field", dt { "Outstanding" } dd { "{money(refund.outstanding_minor, &refund.currency)}" } }
            div { class: "fin-field", dt { "Direction" } dd { "{refund.direction}" } }
            div { class: "fin-field", dt { "Status" } dd { "{refund.status}" } }
            div { class: "fin-field", dt { "Beneficiary" } dd { "{beneficiary}" } }
            div { class: "fin-field", dt { "Version" } dd { "{refund.version}" } }
        }
        if detail.instructions.is_empty() {
            p { class: "fin-muted", "No payment instructions yet." }
        } else {
            div { class: "fin-lines-wrap",
                table { class: "fin-lines",
                    thead { tr {
                        th { "Planned date" }
                        th { "Bank account" }
                        th { "Status" }
                        th { class: "fin-num", "Amount" }
                    } }
                    tbody {
                        for instruction in detail.instructions.clone() {
                            tr { key: "{instruction.id}",
                                td { "{instruction.planned_date}" }
                                td { "{instruction.bank_account}" }
                                td { "{instruction.status}" }
                                td { class: "fin-num", "{money(instruction.amount_minor, &refund.currency)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn payment_detail(detail: &PaymentDetail) -> Element {
    let payment = &detail.payment;
    let counterparty = if payment.counterparty.trim().is_empty() {
        match &detail.party_code {
            Some(code) if !code.trim().is_empty() => code.clone(),
            _ => "Not recorded".to_owned(),
        }
    } else {
        payment.counterparty.clone()
    };
    let bank = detail.bank_account.as_deref().unwrap_or("Not assigned");
    let settlement = detail
        .settlement_invoice_id
        .as_deref()
        .unwrap_or("Not recorded");
    let approved_by = detail.approved_by.as_deref().unwrap_or("Not recorded");
    let released_by = detail.released_by.as_deref().unwrap_or("Not recorded");
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{payment.number}" } }
            div { class: "fin-field", dt { "Kind" } dd { "{payment.kind}" } }
            div { class: "fin-field", dt { "Counterparty" } dd { "{counterparty}" } }
            div { class: "fin-field", dt { "Date" } dd { "{payment.payment_date}" } }
            div { class: "fin-field", dt { "Amount" } dd { "{money(payment.amount_minor, &payment.currency)}" } }
            div { class: "fin-field", dt { "Outstanding" } dd { "{money(payment.outstanding_minor, &payment.currency)}" } }
            div { class: "fin-field", dt { "Withheld" } dd { "{money(detail.withheld_minor, &payment.currency)}" } }
            div { class: "fin-field", dt { "Status" } dd { "{payment.status}" } }
            div { class: "fin-field", dt { "Bank account" } dd { "{bank}" } }
            div { class: "fin-field", dt { "Settlement invoice" } dd { "{settlement}" } }
            div { class: "fin-field", dt { "Version" } dd { "{detail.version}" } }
            div { class: "fin-field", dt { "Created by" } dd { "{detail.created_by}" } }
            div { class: "fin-field", dt { "Approved by" } dd { "{approved_by}" } }
            div { class: "fin-field", dt { "Released by" } dd { "{released_by}" } }
        }
        if detail.allocations.is_empty() {
            p { class: "fin-muted", "No allocations yet." }
        } else {
            div { class: "fin-lines-wrap",
                table { class: "fin-lines",
                    thead { tr {
                        th { "Invoice" }
                        th { "Status" }
                        th { class: "fin-num", "Amount" }
                    } }
                    tbody {
                        for allocation in detail.allocations.clone() {
                            tr { key: "{allocation.id}",
                                td { "{allocation.invoice_number}" }
                                td { "{allocation.status}" }
                                td { class: "fin-num", "{money(allocation.amount_minor, &payment.currency)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct PayPort(Arc<dyn FinancePort>);

impl PartialEq for PayPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn PaymentDecisionView(port: PayPort, detail: PaymentDetail, done: Callback<()>) -> Element {
    if can_approve_payment(&detail) {
        PaymentDecisionForm(port.0, detail, true, done)
    } else if can_release_payment(&detail) {
        PaymentDecisionForm(port.0, detail, false, done)
    } else {
        let note = if matches!(detail.payment.status.as_str(), "draft" | "in_review") {
            pay_approve_note(&detail)
        } else {
            pay_release_note(&detail)
        };
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn PaymentDecisionForm(
    port: Arc<dyn FinancePort>,
    detail: PaymentDetail,
    approve: bool,
    done: Callback<()>,
) -> Element {
    let payment_number = detail.payment.number.clone();
    let amount_text = money(detail.payment.amount_minor, &detail.payment.currency);
    let version = detail.version;
    let action = if approve { "Approve" } else { "Release" };
    let verb = if approve { "approval" } else { "release" };
    let mut proof_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPayDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PayDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PayDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    if a.input.approve {
                        p.approve_payment(
                            &a.input.payment_id,
                            a.input.expected_version,
                            &a.input.proof,
                            &a.key,
                        )
                        .await
                    } else {
                        p.release_payment(
                            &a.input.payment_id,
                            a.input.expected_version,
                            &a.input.proof,
                            &a.key,
                        )
                        .await
                    },
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(PayDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_payment_detail(&found.decided.id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_pay_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_pay_line(held_item)));
            }
            return;
        }
        match build_pay_decision(&detail_prepare, approve, &proof_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| payment_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPayDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(PayDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let proof_now = proof_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain =
        *latched_uncertain.read() || held_pay_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "{action} this payment" }
            if approve {
                p { class: "fin-muted", "Approving confirms payment {payment_number} (version {version}, amount {amount_text}). It requires finance.write and finance.approve, and a reviewer other than the creator — the server re-checks both and refuses if the payment changed since it was loaded." }
            } else {
                p { class: "fin-muted", "Releasing payment {payment_number} (version {version}, amount {amount_text}) hands it to bank confirmation next. It requires finance.write and finance.pay, and a third person other than the creator and approver — the server re-checks both and refuses if the payment changed since it was loaded." }
            }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payment was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-payment-proof", "{action} evidence" }
                input {
                    id: "fin-payment-proof",
                    class: "fin-input",
                    value: "{proof_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        proof_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare {verb}"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending {verb} request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared {verb}" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Payment" } dd { "{current.input.number}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Evidence" } dd { "{current.input.proof}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the evidence discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Sending…" } else { "{action} payment" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh payment"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_pay_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this {verb}, so the payment is unchanged. Try again resends exactly this {verb} under the same reference; editing the evidence discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh payment"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "{action} confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{pay_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    if current_receipt.decided.bank_evidence_required {
                        p { class: "fin-muted", "Bank evidence is required to confirm this release next." }
                    }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{payment_number}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Evidence" } dd { "{current_receipt.input.proof}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the payment record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the payment record could not be re-read ({error_line(error)}). Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the payment could not be found on re-read. Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_pay_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the payment record has the confirmed status and version." }
                                {payment_detail(found)}
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this payment before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct RefundPort(Arc<dyn FinancePort>);

impl PartialEq for RefundPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn RefundApproveView(port: RefundPort, detail: RefundDetail, done: Callback<()>) -> Element {
    if can_approve_refund(&detail) {
        RefundApproveForm(port.0, detail, done)
    } else {
        match approve_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn RefundApproveForm(
    port: Arc<dyn FinancePort>,
    detail: RefundDetail,
    done: Callback<()>,
) -> Element {
    let refund_number = detail.refund.number.clone();
    let amount_text = money(detail.refund.amount_minor, &detail.refund.currency);
    let version = detail.refund.version;
    let seed_name = detail.refund.beneficiary_name.clone().unwrap_or_default();
    let seed_account = detail
        .refund
        .beneficiary_account
        .clone()
        .unwrap_or_default();
    let mut reason_in = use_signal(String::new);
    let mut name_in = use_signal(|| seed_name);
    let mut account_in = use_signal(|| seed_account);
    let mut prepared = use_signal(|| None::<PreparedApprove>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<ApproveAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<ApproveReceipt>);
    let approve_port = port.clone();
    let approve_res = use_resource(move || {
        let p = approve_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.approve_refund(
                        &a.input.refund_id,
                        a.input.expected_version,
                        &a.input.reason,
                        &a.input.beneficiary_name,
                        &a.input.beneficiary_account,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*approve_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(approved) => {
                latched_uncertain.set(false);
                receipt.set(Some(ApproveReceipt {
                    approved,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_refund_detail(&found.approved.id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_approve_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_approve_line(held_item)));
            }
            return;
        }
        match build_approve(
            &detail_prepare,
            &reason_in.read().clone(),
            &name_in.read().clone(),
            &account_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| approve_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedApprove { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(ApproveAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let name_now = name_in.read().clone();
    let account_now = account_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_approve_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Approve this refund" }
            p { class: "fin-muted", "Approving confirms refund {refund_number} (version {version}, amount {amount_text}) for payment. It requires finance.read and finance.approve, and a reviewer other than the creator or requester — the server re-checks both and refuses if the refund changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This refund was approved below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-refund-reason", "Approval reason" }
                input {
                    id: "fin-refund-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-refund-name", "Beneficiary name" }
                input {
                    id: "fin-refund-name",
                    class: "fin-input",
                    value: "{name_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        name_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-refund-account", "Beneficiary account" }
                input {
                    id: "fin-refund-account",
                    class: "fin-input",
                    value: "{account_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        account_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare approval"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending approval request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared approval" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Refund" } dd { "{current.input.number}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Beneficiary" } dd { "{current.input.beneficiary_name} · {current.input.beneficiary_account}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Approving uses the secure reference held for this prepared approval. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Approving…" } else { "Approve refund" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh refund"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_approve_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this approval, so the refund is unchanged. Try again resends exactly this approval under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh refund"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Approval confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{approve_notice(&current_receipt.approved, &refund_number, current_receipt.input.amount_minor, &current_receipt.input.currency)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{refund_number}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.approved.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.approved.version}" } }
                        div { class: "fin-field", dt { "Beneficiary" } dd { "{current_receipt.input.beneficiary_name} · {current_receipt.input.beneficiary_account}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the refund record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The approval was confirmed, but the refund record could not be re-read ({error_line(error)}). Reopen this refund before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The approval was confirmed, but the refund could not be found on re-read. Reopen this refund before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_approve(&current_receipt.approved, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the refund record is approved with the exact beneficiary." }
                                {refund_detail(found)}
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this refund before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn RefundPrepareView(port: RefundPort, detail: RefundDetail, done: Callback<()>) -> Element {
    let eligible = can_prepare_refund(&detail);
    let ctx_port = port.0.clone();
    let want = detail.refund.id.clone();
    let context = use_resource(move || {
        let p = ctx_port.clone();
        let want = want.clone();
        async move {
            if eligible {
                p.get_refund_payout_context(&want).await
            } else {
                Ok(None)
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = context;
        r.restart();
    });
    if !eligible {
        return match refund_prepare_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        };
    }
    let got = context.read();
    let refreshed = done;
    match view((*got).as_ref()) {
        View::Wait => rsx! {
            p { class: "fin-muted", role: "status", aria_live: "polite", "Loading payout options…" }
        },
        View::Fail(error) => rsx! {
            div { class: "fin-void",
                {fail_block(error, retry)}
            }
        },
        View::Ready(Some(ctx)) => {
            if ctx.refund_id == detail.refund.id
                && ctx.status == "approved"
                && ctx.version == detail.refund.version
                && ctx.can_pay
                && ctx.outstanding_minor == detail.refund.outstanding_minor
            {
                RefundPrepareForm(port.0.clone(), detail.clone(), ctx.clone(), refreshed)
            } else {
                rsx! {
                    div { class: "fin-void",
                        p { class: "fin-muted", "This refund changed since it was loaded. Refresh the refund, then prepare the payout again." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn fin-btn-ghost",
                                onclick: move |_| refreshed.call(()),
                                "Refresh refund"
                            }
                        }
                    }
                }
            }
        }
        View::Ready(None) => rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "This refund was not found." }
            }
        },
    }
}

#[allow(non_snake_case)]
fn RefundPrepareForm(
    port: Arc<dyn FinancePort>,
    detail: RefundDetail,
    context: RefundPayoutContext,
    done: Callback<()>,
) -> Element {
    let refund_number = detail.refund.number.clone();
    let outstanding_text = money(detail.refund.outstanding_minor, &detail.refund.currency);
    let version = detail.refund.version;
    let seed_amount = minor_text(detail.refund.outstanding_minor);
    let seed_date = context.return_date.clone().unwrap_or_default();
    let seed_cash = if context.accounts.len() == 1 {
        context.accounts[0].id.clone()
    } else {
        String::new()
    };
    let mut amount_in = use_signal(|| seed_amount);
    let mut date_in = use_signal(|| seed_date);
    let mut cash_in = use_signal(|| seed_cash);
    let mut gain_in = use_signal(String::new);
    let mut loss_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedRefundPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<RefundPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<RefundPrepareReceipt>);
    let prepare_port = port.clone();
    let prepare_res = use_resource(move || {
        let p = prepare_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let input = refund_instruction_input(&a.input);
                    Some((
                        a.key.clone(),
                        p.prepare_refund_instruction(&a.input.refund_id, &input, &a.key)
                            .await,
                    ))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*prepare_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_instruction) => {
                latched_uncertain.set(false);
                receipt.set(Some(RefundPrepareReceipt {
                    prepared: prepared_instruction,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => Some(p.get_refund_detail(&found.prepared.obligation_id).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let detail_prepare = detail.clone();
    let context_prepare = context.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_refund_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_refund_prepare_line(held_item)));
            }
            return;
        }
        match build_refund_prepare(
            &detail_prepare,
            &context_prepare,
            &amount_in.read().clone(),
            &date_in.read().clone(),
            &cash_in.read().clone(),
            &gain_in.read().clone(),
            &loss_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| refund_instruction_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedRefundPrepare { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(RefundPrepareAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let amount_now = amount_in.read().clone();
    let date_now = date_in.read().clone();
    let cash_now = cash_in.read().clone();
    let gain_now = gain_in.read().clone();
    let loss_now = loss_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_refund_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let gain_candidates = refund_fx_gain_candidates(&context)
        .iter()
        .map(|account| (*account).clone())
        .collect::<Vec<RefundAccountRef>>();
    let loss_candidates = refund_fx_loss_candidates(&context)
        .iter()
        .map(|account| (*account).clone())
        .collect::<Vec<RefundAccountRef>>();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare payout instruction" }
            p { class: "fin-muted", "Preparing reserves refund {refund_number} (version {version}, outstanding {outstanding_text}) for payment from the cash account. It requires finance.read and finance.pay from a treasury officer other than the creator or approver — the server re-checks both and refuses if the refund changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payout was prepared below. Reopen the refund to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-refund-prepare-amount", "Payout amount" }
                input {
                    id: "fin-refund-prepare-amount",
                    class: "fin-input",
                    value: "{amount_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        amount_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-refund-prepare-date", "Planned date" }
                input {
                    id: "fin-refund-prepare-date",
                    class: "fin-input",
                    value: "{date_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        date_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-refund-prepare-cash", "Cash account" }
                if context.accounts.is_empty() {
                    p { class: "fin-muted", "No cash account is available for this payout." }
                } else {
                    select {
                        id: "fin-refund-prepare-cash",
                        class: "fin-select",
                        value: "{cash_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            cash_in.set(event.value());
                            reset_prepared.call(());
                        },
                        option { value: "", "Choose a cash account" }
                        for account in context.accounts.clone() {
                            option { key: "{account.id}", value: "{account.id}", "{refund_account_label(&account)}" }
                        }
                    }
                }
                if !gain_candidates.is_empty() {
                    label { class: "fin-label", r#for: "fin-refund-prepare-gain", "FX gain account (optional)" }
                    select {
                        id: "fin-refund-prepare-gain",
                        class: "fin-select",
                        value: "{gain_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            gain_in.set(event.value());
                            reset_prepared.call(());
                        },
                        option { value: "", "None" }
                        for account in gain_candidates.clone() {
                            option { key: "{account.id}", value: "{account.id}", "{refund_account_label(&account)}" }
                        }
                    }
                }
                if !loss_candidates.is_empty() {
                    label { class: "fin-label", r#for: "fin-refund-prepare-loss", "FX loss account (optional)" }
                    select {
                        id: "fin-refund-prepare-loss",
                        class: "fin-select",
                        value: "{loss_now}",
                        disabled: busy || locked,
                        onchange: move |event| {
                            loss_in.set(event.value());
                            reset_prepared.call(());
                        },
                        option { value: "", "None" }
                        for account in loss_candidates.clone() {
                            option { key: "{account.id}", value: "{account.id}", "{refund_account_label(&account)}" }
                        }
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked || context.accounts.is_empty(),
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare payout"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending payout request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared payout" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Refund" } dd { "{current.input.number}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Planned date" } dd { "{current.input.planned_date}" } }
                            div { class: "fin-field", dt { "Cash account" } dd { "{current.input.cash_account_id}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this prepared payout. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare payout instruction" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh refund"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_refund_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this payout, so the refund is unchanged. Try again resends exactly this instruction under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh refund"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Payout prepared" }
                    p { class: "fin-balance-ok", role: "status", "{refund_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Instruction" } dd { "{current_receipt.prepared.id}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Amount" } dd { "{money(current_receipt.input.amount_minor, &current_receipt.input.currency)}" } }
                        div { class: "fin-field", dt { "Planned date" } dd { "{current_receipt.input.planned_date}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the refund record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payout was prepared, but the refund record could not be re-read ({error_line(error)}). Reopen this refund before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payout was prepared, but the refund could not be found on re-read. Reopen this refund before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_refund_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the refund record carries this exact payout instruction." }
                                {refund_detail(found)}
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this refund before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FinanceHome(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let invoices = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let second = port.clone();
    let journals = use_resource(move || {
        let p = second.clone();
        async move { p.list_journals(None).await }
    });
    let third = port.clone();
    let refunds = use_resource(move || {
        let p = third.clone();
        async move { p.list_refunds().await }
    });
    let fourth = port.clone();
    let payments = use_resource(move || {
        let p = fourth.clone();
        async move { p.list_payments().await }
    });
    let got_invoices = invoices.read();
    let (inv_value, inv_caption) = tile(view((*got_invoices).as_ref()), |page: &InvoicePage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_journals = journals.read();
    let (jou_value, jou_caption) = tile(view((*got_journals).as_ref()), |page: &JournalPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_refunds = refunds.read();
    let (ref_value, ref_caption) = tile(view((*got_refunds).as_ref()), |page: &RefundPage| {
        (page.items.len(), false)
    });
    let got_payments = payments.read();
    let (pay_value, pay_caption) = tile(view((*got_payments).as_ref()), |page: &PaymentPage| {
        (page.items.len(), false)
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Finance home", &holding_slug)}
            section { class: "fin-tiles", aria_label: "Finance summary",
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Invoices" }
                    span { class: "fin-tile-value", "{inv_value}" }
                    span { class: "fin-tile-caption", "{inv_caption}" }
                }
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Journals" }
                    span { class: "fin-tile-value", "{jou_value}" }
                    span { class: "fin-tile-caption", "{jou_caption}" }
                }
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Refunds" }
                    span { class: "fin-tile-value", "{ref_value}" }
                    span { class: "fin-tile-caption", "{ref_caption}" }
                }
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Payments" }
                    span { class: "fin-tile-value", "{pay_value}" }
                    span { class: "fin-tile-caption", "{pay_caption}" }
                }
            }
            BankReconcileView { port: BankPort(port.clone()) }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "fin-empty",
            p { class: "fin-empty-title", "{title}" }
            p { class: "fin-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_invoice_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut page_cursor = use_signal(|| None::<String>);
    let mut cursor_ready = use_signal(|| false);
    let mut more_items = use_signal(Vec::<Invoice>::new);
    let mut more_req = use_signal(|| None::<String>);
    let mut more_tick = use_signal(|| 0u64);
    let mut more_error = use_signal(|| None::<FinanceError>);
    use_effect(move || {
        if *cursor_ready.read() {
            return;
        }
        if let Some(Ok(page)) = &*list.read() {
            let next = page.next_cursor.clone();
            page_cursor.set(next);
            cursor_ready.set(true);
        }
    });
    let more_port = port.clone();
    let more_res = use_resource(move || {
        let p = more_port.clone();
        async move {
            let _run = more_tick.read();
            match more_req.read().clone() {
                Some(cursor) => Some((cursor.clone(), p.list_invoices(Some(&cursor)).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = more_req.read().clone() else {
            return;
        };
        let outcome = (*more_res.read()).clone().flatten();
        let Some((came_cursor, result)) = outcome else {
            return;
        };
        if came_cursor != current {
            return;
        }
        more_req.set(None);
        match result {
            Ok(page) => {
                let base = match &*list.read() {
                    Some(Ok(first_page)) => first_page.items.clone(),
                    _ => Vec::new(),
                };
                let merged = merge_invoices(&base, &more_items.read().clone(), &page.items);
                more_items.set(merged);
                page_cursor.set(page.next_cursor);
                more_error.set(None);
            }
            Err(error) => {
                more_error.set(Some(error));
            }
        }
    });
    let got = list.read();
    let more_now = more_items.read().clone();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => {
            let mut merged = invoice_rows(page);
            merged.extend(more_now.iter().map(invoice_row));
            (merged, None)
        }
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let cursor_now = page_cursor.read().clone();
    let more_busy = more_req.read().is_some();
    let more_error_now = more_error.read().clone();
    let reset_more = Callback::new(move |_: ()| {
        more_items.set(Vec::new());
        more_req.set(None);
        more_error.set(None);
        page_cursor.set(None);
        cursor_ready.set(false);
    });
    let load_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let mut cursor = page_cursor.read().clone();
        if cursor.is_none() {
            if let Some(Ok(page)) = &*list.read() {
                cursor = page.next_cursor.clone();
            }
        }
        let Some(cursor) = cursor else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let Some(cursor) = page_cursor.read().clone() else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_list = Callback::new(move |_: ()| {
        reset_more.call(());
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        reset_more.call(());
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoices", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoices",
                h2 { class: "fin-h2", "Invoices" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No invoices yet" }
                        p { class: "fin-muted", "New invoices will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && cursor_now.is_some() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: more_busy,
                            onclick: move |_| load_more.call(()),
                            if more_busy { "Loading…" } else { "Load more" }
                        }
                    }
                }
                if let Some(error) = &more_error_now {
                    {fail_block(error, retry_more)}
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Invoice record",
                    h2 { class: "fin-h2", "Invoice {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.invoice.id == *id {
                                {invoice_detail(detail)}
                                InvoiceVoidView { port: VoidPort(port.clone()), detail: detail.clone(), done: refreshed }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Invoice not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_invoice_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoice", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoice record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {invoice_detail(detail)}
                        InvoiceVoidView { port: VoidPort(port.clone()), detail: detail.clone(), done: refreshed }
                    },
                    View::Ready(None) => not_found("Invoice not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_journals(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_journal_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut page_cursor = use_signal(|| None::<String>);
    let mut cursor_ready = use_signal(|| false);
    let mut more_items = use_signal(Vec::<Journal>::new);
    let mut more_req = use_signal(|| None::<String>);
    let mut more_tick = use_signal(|| 0u64);
    let mut more_error = use_signal(|| None::<FinanceError>);
    use_effect(move || {
        if *cursor_ready.read() {
            return;
        }
        if let Some(Ok(page)) = &*list.read() {
            let next = page.next_cursor.clone();
            page_cursor.set(next);
            cursor_ready.set(true);
        }
    });
    let more_port = port.clone();
    let more_res = use_resource(move || {
        let p = more_port.clone();
        async move {
            let _run = more_tick.read();
            match more_req.read().clone() {
                Some(cursor) => Some((cursor.clone(), p.list_journals(Some(&cursor)).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = more_req.read().clone() else {
            return;
        };
        let outcome = (*more_res.read()).clone().flatten();
        let Some((came_cursor, result)) = outcome else {
            return;
        };
        if came_cursor != current {
            return;
        }
        more_req.set(None);
        match result {
            Ok(page) => {
                let base = match &*list.read() {
                    Some(Ok(first_page)) => first_page.items.clone(),
                    _ => Vec::new(),
                };
                let merged = merge_journals(&base, &more_items.read().clone(), &page.items);
                more_items.set(merged);
                page_cursor.set(page.next_cursor);
                more_error.set(None);
            }
            Err(error) => {
                more_error.set(Some(error));
            }
        }
    });
    let got = list.read();
    let more_now = more_items.read().clone();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => {
            let mut merged = journal_rows(page);
            merged.extend(more_now.iter().map(journal_row));
            (merged, None)
        }
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let cursor_now = page_cursor.read().clone();
    let more_busy = more_req.read().is_some();
    let more_error_now = more_error.read().clone();
    let reset_more = Callback::new(move |_: ()| {
        more_items.set(Vec::new());
        more_req.set(None);
        more_error.set(None);
        page_cursor.set(None);
        cursor_ready.set(false);
    });
    let load_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let mut cursor = page_cursor.read().clone();
        if cursor.is_none() {
            if let Some(Ok(page)) = &*list.read() {
                cursor = page.next_cursor.clone();
            }
        }
        let Some(cursor) = cursor else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_more = Callback::new(move |_: ()| {
        if more_req.read().is_some() {
            return;
        }
        let Some(cursor) = page_cursor.read().clone() else {
            return;
        };
        more_error.set(None);
        more_req.set(Some(cursor));
        let next_tick = more_tick.read().saturating_add(1);
        more_tick.set(next_tick);
    });
    let retry_list = Callback::new(move |_: ()| {
        reset_more.call(());
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let fresh_list = Callback::new(move |id: String| {
        reset_more.call(());
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        reset_more.call(());
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journals", &holding_slug)}
            section { class: "fin-card", aria_label: "Journals",
                h2 { class: "fin-h2", "Journals" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No journals yet" }
                        p { class: "fin-muted", "New journals will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
                if !waiting && list_error.is_none() && cursor_now.is_some() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: more_busy,
                            onclick: move |_| load_more.call(()),
                            if more_busy { "Loading…" } else { "Load more" }
                        }
                    }
                }
                if let Some(error) = &more_error_now {
                    {fail_block(error, retry_more)}
                }
            }
            JournalCreateView { port: CreatePort(port.clone()), done: fresh_list }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Journal record",
                    h2 { class: "fin-h2", "Journal {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.journal.id == *id {
                                div { key: "{detail.journal.id}", JournalDetailView { detail: detail.clone() } JournalCorrectionView { port: CorrectionPort(port.clone()), detail: detail.clone(), done: refreshed } JournalPostView { port: PostPort(port.clone()), detail: detail.clone(), done: refreshed } JournalReversalView { port: ReversalPort(port.clone()), detail: detail.clone(), done: refreshed } }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Journal not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalCreate(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let done = Callback::new(move |_: String| {});
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("New manual journal", &holding_slug)}
            JournalCreateView { port: CreatePort(port.clone()), done }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_journal_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journal", &holding_slug)}
            section { class: "fin-card", aria_label: "Journal record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! { div { key: "{detail.journal.id}", JournalDetailView { detail: detail.clone() } JournalCorrectionView { port: CorrectionPort(port.clone()), detail: detail.clone(), done: refreshed } JournalPostView { port: PostPort(port.clone()), detail: detail.clone(), done: refreshed } JournalReversalView { port: ReversalPort(port.clone()), detail: detail.clone(), done: refreshed } } },
                    View::Ready(None) => not_found("Journal not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BankReconciliation(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Bank reconciliation", &holding_slug)}
            BankReconcileView { port: BankPort(port.clone()) }
        }
    }
}

#[allow(non_snake_case)]
pub fn RefundList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_refunds().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_refund_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (refund_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Refunds", &holding_slug)}
            section { class: "fin-card", aria_label: "Refunds",
                h2 { class: "fin-h2", "Refunds" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No refunds yet" }
                        p { class: "fin-muted", "Refund obligations will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Refund record",
                    h2 { class: "fin-h2", "Refund {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.refund.id == *id {
                                div { key: "{detail.refund.id}",
                                    {refund_detail(detail)}
                                    RefundApproveView { port: RefundPort(port.clone()), detail: detail.clone(), done: refreshed }
                                }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Refund not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RefundRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_refund_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Refund", &holding_slug)}
            section { class: "fin-card", aria_label: "Refund record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div { key: "{detail.refund.id}",
                            {refund_detail(detail)}
                            RefundApproveView { port: RefundPort(port.clone()), detail: detail.clone(), done: refreshed }
                            RefundPrepareView { port: RefundPort(port.clone()), detail: detail.clone(), done: refreshed }
                        }
                    },
                    View::Ready(None) => not_found("Refund not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PaymentList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_payments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_payment_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (payment_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Payments", &holding_slug)}
            section { class: "fin-card", aria_label: "Payments",
                h2 { class: "fin-h2", "Payments" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No payments yet" }
                        p { class: "fin-muted", "Controlled payments and receipts will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Payment record",
                    h2 { class: "fin-h2", "Payment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            if detail.payment.id == *id {
                                div { key: "{detail.payment.id}",
                                    {payment_detail(detail)}
                                    PaymentDecisionView { port: PayPort(port.clone()), detail: detail.clone(), done: refreshed }
                                }
                            } else {
                                p { class: "fin-muted", role: "status", aria_live: "polite", "Loading…" }
                            }
                        },
                        View::Ready(None) => not_found("Payment not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PaymentRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_payment_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Payment", &holding_slug)}
            section { class: "fin-card", aria_label: "Payment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        div { key: "{detail.payment.id}",
                            {payment_detail(detail)}
                            PaymentDecisionView { port: PayPort(port.clone()), detail: detail.clone(), done: refreshed }
                        }
                    },
                    View::Ready(None) => not_found("Payment not found"),
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedBookCreate {
    input: BookPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BookCreateAttempt {
    key: String,
    input: BookPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BookCreateReceipt {
    prepared: PreparedBookRule,
    input: BookPrepareDraft,
}

fn held_book_create_uncertain(
    held: Option<&PreparedBookCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_book_create_line(held: &PreparedBookCreate) -> String {
    format!(
        "Result unknown: this book rule may already have been prepared ({} → {}). Try again resends exactly this preparation under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the books list, or reload, to see whether it landed before changing anything.",
        held.input.primary_name, held.input.secondary_name
    )
}

fn seed_book_rows(
    workspace: &BookWorkspace,
    primary_chart_id: &str,
    secondary_chart_id: &str,
) -> Vec<(String, String)> {
    let primaries: Vec<&str> = workspace
        .accounts
        .iter()
        .filter(|account| account.chart_id == primary_chart_id)
        .map(|account| account.id.as_str())
        .collect();
    let secondaries: Vec<&str> = workspace
        .accounts
        .iter()
        .filter(|account| account.chart_id == secondary_chart_id)
        .map(|account| account.id.as_str())
        .collect();
    let mut rows: Vec<(String, String)> = primaries
        .iter()
        .zip(secondaries.iter())
        .take(2)
        .map(|(p, s)| ((*p).to_owned(), (*s).to_owned()))
        .collect();
    while rows.len() < 2 {
        rows.push((String::new(), String::new()));
    }
    rows
}

#[allow(non_snake_case)]
fn BookPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: BookWorkspace,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        BookPrepareForm(port, workspace, done)
    } else {
        match book_write_note(&workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn BookPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: BookWorkspace,
    done: Callback<()>,
) -> Element {
    let seed_primary = workspace
        .charts
        .first()
        .map(|chart| chart.id.clone())
        .unwrap_or_default();
    let seed_secondary = workspace
        .charts
        .get(1)
        .map(|chart| chart.id.clone())
        .unwrap_or_else(|| seed_primary.clone());
    let seed_period = workspace
        .periods
        .first()
        .map(|period| period.id.clone())
        .unwrap_or_default();
    let seed_rows = seed_book_rows(&workspace, &seed_primary, &seed_secondary);
    let mut primary_sel = use_signal(|| seed_primary);
    let mut secondary_sel = use_signal(|| seed_secondary);
    let mut period_sel = use_signal(|| seed_period);
    let mut date_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut rows_sig = use_signal(|| seed_rows);
    let mut prepared = use_signal(|| None::<PreparedBookCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<BookCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BookCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_book_rule(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(BookCreateReceipt {
                    prepared: created,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_book_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_book_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_book_create_line(held_item)));
            }
            return;
        }
        match build_book_prepare(
            &workspace_prepare,
            &primary_sel.read().clone(),
            &secondary_sel.read().clone(),
            &date_in.read().clone(),
            &period_sel.read().clone(),
            &reason_in.read().clone(),
            &rows_sig.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| book_prepare_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedBookCreate { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(BookCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let workspace_reseed = workspace.clone();
    let reseed_rows = Callback::new(move |_: ()| {
        rows_sig.set(seed_book_rows(
            &workspace_reseed,
            &primary_sel.read().clone(),
            &secondary_sel.read().clone(),
        ));
    });
    let primary_now = primary_sel.read().clone();
    let secondary_now = secondary_sel.read().clone();
    let period_now = period_sel.read().clone();
    let date_now = date_in.read().clone();
    let reason_now = reason_in.read().clone();
    let rows_now = rows_sig.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_book_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let primary_accounts: Vec<&str> = workspace
        .accounts
        .iter()
        .filter(|account| account.chart_id == primary_now)
        .map(|account| account.id.as_str())
        .collect();
    let secondary_accounts: Vec<&str> = workspace
        .accounts
        .iter()
        .filter(|account| account.chart_id == secondary_now)
        .map(|account| account.id.as_str())
        .collect();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a book rule" }
            p { class: "fin-muted", "Preparing drafts a rule that projects the primary book into a secondary book from the opening period. It requires finance.write — the server re-checks it and refuses unbalanced or changed openings. A reviewer with finance.approve decides the draft afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book rule was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-book-primary", "Primary book" }
                select {
                    id: "fin-book-primary",
                    class: "fin-select",
                    value: "{primary_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        primary_sel.set(event.value());
                        reseed_rows.call(());
                        reset_prepared.call(());
                    },
                    option { value: "", "Choose a chart" }
                    for chart in workspace.charts.clone() {
                        option { key: "p-{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-book-secondary", "Secondary book" }
                select {
                    id: "fin-book-secondary",
                    class: "fin-select",
                    value: "{secondary_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        secondary_sel.set(event.value());
                        reseed_rows.call(());
                        reset_prepared.call(());
                    },
                    option { value: "", "Choose a chart" }
                    for chart in workspace.charts.clone() {
                        option { key: "s-{chart.id}", value: "{chart.id}", "{chart.name} · {chart.base_currency}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-book-date", "Effective date" }
                input {
                    id: "fin-book-date",
                    class: "fin-input",
                    value: "{date_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| {
                        date_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-book-period", "Opening period" }
                select {
                    id: "fin-book-period",
                    class: "fin-select",
                    value: "{period_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        period_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    option { value: "", "Choose a period" }
                    for period in workspace.periods.clone() {
                        option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-book-reason", "Reason" }
                input {
                    id: "fin-book-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                p { class: "fin-label", "Account mappings" }
                for (index, row) in rows_now.iter().enumerate() {
                    div { class: "fin-fields",
                        div { class: "fin-field",
                            label { class: "fin-label", r#for: "fin-book-map-p-{index}", "Primary account" }
                            select {
                                id: "fin-book-map-p-{index}",
                                class: "fin-select",
                                value: "{row.0}",
                                disabled: busy || locked,
                                onchange: move |event| {
                                    let value = event.value();
                                    rows_sig.write()[index].0 = value;
                                    reset_prepared.call(());
                                },
                                option { value: "", "Choose an account" }
                                for account_id in primary_accounts.clone() {
                                    option { key: "mp-{index}-{account_id}", value: "{account_id}", "{book_account_label(&workspace, account_id)}" }
                                }
                            }
                        }
                        div { class: "fin-field",
                            label { class: "fin-label", r#for: "fin-book-map-s-{index}", "Secondary account" }
                            select {
                                id: "fin-book-map-s-{index}",
                                class: "fin-select",
                                value: "{row.1}",
                                disabled: busy || locked,
                                onchange: move |event| {
                                    let value = event.value();
                                    rows_sig.write()[index].1 = value;
                                    reset_prepared.call(());
                                },
                                option { value: "", "Choose an account" }
                                for account_id in secondary_accounts.clone() {
                                    option { key: "ms-{index}-{account_id}", value: "{account_id}", "{book_account_label(&workspace, account_id)}" }
                                }
                            }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy || locked,
                            onclick: move |_| {
                                rows_sig.write().remove(index);
                                reset_prepared.call(());
                            },
                            "Remove mapping"
                        }
                    }
                }
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn fin-btn-ghost",
                        disabled: busy || locked,
                        onclick: move |_| {
                            rows_sig.write().push((String::new(), String::new()));
                            reset_prepared.call(());
                        },
                        "Add mapping"
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare book rule"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending book rule…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared book rule" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Primary book" } dd { "{current.input.primary_name}" } }
                            div { class: "fin-field", dt { "Secondary book" } dd { "{current.input.secondary_name}" } }
                            div { class: "fin-field", dt { "Effective" } dd { "{current.input.input.effective_date}" } }
                            div { class: "fin-field", dt { "Mappings" } dd { "{current.input.input.mappings.len()}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this draft. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare book rule" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh books"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_book_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this preparation, so no book rule was created. Try again resends exactly this preparation under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh books"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Book rule prepared" }
                    p { class: "fin-balance-ok", role: "status", "{book_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Primary book" } dd { "{current_receipt.input.primary_name}" } }
                        div { class: "fin-field", dt { "Secondary book" } dd { "{current_receipt.input.secondary_name}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                        div { class: "fin-field", dt { "Opening rows" } dd { "{current_receipt.prepared.opening.len()}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the books record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The book rule was confirmed, but the books could not be re-read ({error_line(error)}). Reopen the books list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_book_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the draft book rule appears in the books list with these charts and mappings." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the books list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDimensionCreate {
    input: DimensionCreateInput,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DimensionCreateAttempt {
    key: String,
    input: DimensionCreateInput,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DimensionCreateReceipt {
    created: CreatedDimension,
    input: DimensionCreateInput,
}

fn held_dimension_create_uncertain(
    held: Option<&PreparedDimensionCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_dimension_create_line(held: &PreparedDimensionCreate) -> String {
    format!(
        "Result unknown: this dimension may already have been created ({}). Try again resends exactly this creation under the same reference, so it cannot create twice. Terms are locked until this resolves — check the dimensions list, or reload, to see whether it landed before changing anything.",
        held.input.code
    )
}

#[allow(non_snake_case)]
fn DimensionCreateView(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    if can_create_dimension(&access) {
        DimensionCreateForm(port, access, done)
    } else {
        match dimension_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn DimensionCreateForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut code_in = use_signal(String::new);
    let mut name_in = use_signal(String::new);
    let mut required_sel = use_signal(|| "false".to_owned());
    let mut values_sig =
        use_signal(|| vec![DimensionValueForm::blank(), DimensionValueForm::blank()]);
    let mut prepared = use_signal(|| None::<PreparedDimensionCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<DimensionCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<DimensionCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((a.key.clone(), p.create_dimension(&a.input, &a.key).await)),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(DimensionCreateReceipt {
                    created,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_book_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_dimension_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_dimension_create_line(held_item)));
            }
            return;
        }
        match build_dimension(
            &access_prepare,
            &code_in.read().clone(),
            &name_in.read().clone(),
            required_sel.read().as_str() == "true",
            &values_sig.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| dimension_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedDimensionCreate { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(DimensionCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let code_now = code_in.read().clone();
    let name_now = name_in.read().clone();
    let required_now = required_sel.read().clone();
    let values_now = values_sig.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_dimension_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Create a dimension" }
            p { class: "fin-muted", "A dimension is a tracking category (such as branch or cost center) with its own values, usable on book mappings and journal lines. Creating it requires finance.write — the server re-checks it and refuses duplicate value codes." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This dimension was created below. It appears in the dimensions list above." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-dimension-code", "Code" }
                input {
                    id: "fin-dimension-code",
                    class: "fin-input",
                    value: "{code_now}",
                    placeholder: "branch",
                    disabled: busy || locked,
                    oninput: move |event| {
                        code_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-dimension-name", "Name" }
                input {
                    id: "fin-dimension-name",
                    class: "fin-input",
                    value: "{name_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        name_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-dimension-required", "Required on lines" }
                select {
                    id: "fin-dimension-required",
                    class: "fin-select",
                    value: "{required_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        required_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    option { value: "false", "Optional" }
                    option { value: "true", "Required" }
                }
                p { class: "fin-label", "Values" }
                for (index, row) in values_now.iter().enumerate() {
                    div { class: "fin-fields",
                        div { class: "fin-field",
                            label { class: "fin-label", r#for: "fin-dimension-value-code-{index}", "Value code" }
                            input {
                                id: "fin-dimension-value-code-{index}",
                                class: "fin-input",
                                value: "{row.code}",
                                disabled: busy || locked,
                                oninput: move |event| {
                                    let value = event.value();
                                    values_sig.write()[index].code = value;
                                    reset_prepared.call(());
                                },
                            }
                        }
                        div { class: "fin-field",
                            label { class: "fin-label", r#for: "fin-dimension-value-name-{index}", "Value name" }
                            input {
                                id: "fin-dimension-value-name-{index}",
                                class: "fin-input",
                                value: "{row.name}",
                                disabled: busy || locked,
                                oninput: move |event| {
                                    let value = event.value();
                                    values_sig.write()[index].name = value;
                                    reset_prepared.call(());
                                },
                            }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy || locked,
                            onclick: move |_| {
                                values_sig.write().remove(index);
                                reset_prepared.call(());
                            },
                            "Remove value"
                        }
                    }
                }
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn fin-btn-ghost",
                        disabled: busy || locked,
                        onclick: move |_| {
                            values_sig.write().push(DimensionValueForm::blank());
                            reset_prepared.call(());
                        },
                        "Add value"
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare dimension"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending dimension…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared dimension" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Code" } dd { "{current.input.code}" } }
                            div { class: "fin-field", dt { "Name" } dd { "{current.input.name}" } }
                            div { class: "fin-field", dt { "Required" } dd { if current.input.required { "Required" } else { "Optional" } } }
                            div { class: "fin-field", dt { "Values" } dd { "{current.input.values.len()}" } }
                        }
                        for value in current.input.values.clone() {
                            p { class: "fin-muted", "{value.code} · {value.name}" }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this draft. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Creating…" } else { "Create dimension" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh books"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_dimension_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this creation, so no dimension was created. Try again resends exactly this creation under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh books"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Dimension created" }
                    p { class: "fin-balance-ok", role: "status", "{dimension_create_notice(&current_receipt.created, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Code" } dd { "{current_receipt.input.code}" } }
                        div { class: "fin-field", dt { "Name" } dd { "{current_receipt.input.name}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.created.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.created.version}" } }
                        div { class: "fin-field", dt { "Values" } dd { "{current_receipt.input.values.len()}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the books record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The dimension was confirmed, but the books could not be re-read ({error_line(error)}). Reopen the books list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_dimension_create(&current_receipt.created, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the dimension appears in the dimensions list with these values." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the books list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedBookDecision {
    input: BookDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BookDecisionAttempt {
    key: String,
    input: BookDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BookDecisionReceipt {
    decided: DecidedBookRule,
    input: BookDecisionDraft,
}

fn held_book_decision_uncertain(
    held: Option<&PreparedBookDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_book_decision_line(held: &PreparedBookDecision) -> String {
    format!(
        "Result unknown: this book rule {} may already have applied. Try again resends exactly this {} under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the books list, or reload, to see whether it landed before changing anything.",
        if held.input.approve {
            "approval"
        } else {
            "rejection"
        },
        if held.input.approve {
            "approval"
        } else {
            "rejection"
        },
    )
}

#[allow(non_snake_case)]
fn BookDecisionView(
    port: Arc<dyn FinancePort>,
    rule: BookRule,
    access: Access,
    done: Callback<()>,
) -> Element {
    if can_decide_book(&rule, &access) {
        BookDecisionForm(port, rule, access, done)
    } else {
        match book_decide_note(&rule, &access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn BookDecisionForm(
    port: Arc<dyn FinancePort>,
    rule: BookRule,
    access: Access,
    done: Callback<()>,
) -> Element {
    let rule_id = rule.id.clone();
    let heading = format!("{} → {}", rule.primary_name, rule.secondary_name);
    let version = rule.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedBookDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<BookDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<BookDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    if a.input.approve {
                        p.approve_book_rule(
                            &a.input.rule_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    } else {
                        p.reject_book_rule(
                            &a.input.rule_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    },
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(BookDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_book_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let rule_prepare = rule.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |approve: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_book_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_book_decision_line(held_item)));
            }
            return;
        }
        match build_book_decision(
            &rule_prepare,
            &access_prepare,
            approve,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| book_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedBookDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(BookDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_book_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this book rule" }
            p { class: "fin-muted", "Deciding applies to book rule {heading} (version {version}). It requires finance.approve — the server re-checks it and refuses if the rule changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book rule was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-book-decision-reason", "Decision reason" }
                input {
                    id: "fin-book-decision-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(true),
                            "Prepare approval"
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(false),
                            "Prepare rejection"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Book rule" } dd { "{current.input.primary_name} → {current.input.secondary_name}" } }
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.approve { "Approve" } else { "Reject" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else if current.input.approve { "Approve book rule" } else { "Reject book rule" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh book rule"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_book_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the book rule is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh book rule"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{book_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Book rule" } dd { "{heading}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reason" } dd { "{current_receipt.input.reason}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the books record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the books could not be re-read ({error_line(error)}). Reopen this book rule before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_book_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the book rule record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this book rule before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Book rule {rule_id} decided." }
                }
            }
        }
    }
}

fn book_rule_detail(workspace: &BookWorkspace, rule: &BookRule) -> Element {
    let mappings = mappings_for(workspace, &rule.id);
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Primary book" } dd { "{rule.primary_name}" } }
            div { class: "fin-field", dt { "Secondary book" } dd { "{rule.secondary_name}" } }
            div { class: "fin-field", dt { "Effective" } dd { "{rule.effective_date}" } }
            div { class: "fin-field", dt { "Status" } dd { "{rule.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{rule.version}" } }
        }
        if mappings.is_empty() {
            p { class: "fin-muted", "No account mappings yet." }
        } else {
            div { class: "fin-lines-wrap",
                table { class: "fin-lines",
                    thead { tr {
                        th { "Primary account" }
                        th { "Secondary account" }
                    } }
                    tbody {
                        for mapping in mappings {
                            tr { key: "{mapping.primary_account_id}-{mapping.secondary_account_id}",
                                td { "{book_account_label(workspace, &mapping.primary_account_id)}" }
                                td { "{book_account_label(workspace, &mapping.secondary_account_id)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BookMappings(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace = use_resource(move || {
        let p = first.clone();
        async move { p.get_book_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(book) => (book_rows(book), Some(book.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let dim_lines: Vec<(String, String)> = match &data {
        Some(book) => book
            .definitions
            .iter()
            .map(|definition| {
                let values = book
                    .values
                    .iter()
                    .filter(|value| value.dimension_id == definition.id)
                    .map(|value| format!("{} · {}", value.code, value.name))
                    .collect::<Vec<_>>()
                    .join(", ");
                let sub = join_bits(&[
                    &definition.code,
                    if definition.required {
                        "required"
                    } else {
                        "optional"
                    },
                    &definition.status,
                ]);
                (format!("{} — {}", definition.name, sub), values)
            })
            .collect(),
        None => Vec::new(),
    };
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Books", &holding_slug)}
            section { class: "fin-card", aria_label: "Books",
                h2 { class: "fin-h2", "Books" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(book) = &data {
                    p { class: "fin-muted", "{book_summary(book)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No secondary books yet" }
                        p { class: "fin-muted", "Book rules that project the primary book into a secondary book will appear here." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Book rule",
                    match &data {
                        Some(book) => {
                            let rule = book.rules.iter().find(|item| &item.id == id);
                            rsx! {
                                match rule {
                                    Some(found) => rsx! {
                                        h2 { class: "fin-h2", "Book rule {found.primary_name} → {found.secondary_name}" }
                                        div { {book_rule_detail(book, found)} }
                                        {BookDecisionView(port.clone(), found.clone(), book.access.clone(), done)}
                                    },
                                    None => not_found("Book rule not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Book rule not found")}
                            }
                        },
                    }
                }
            }
            if let Some(book) = &data {
                section { class: "fin-card", aria_label: "New book rule",
                    h2 { class: "fin-h2", "New book rule" }
                    {BookPrepareView(port.clone(), book.clone(), done)}
                }
            }
            if data.is_some() {
                section { class: "fin-card", aria_label: "Dimensions",
                    h2 { class: "fin-h2", "Dimensions" }
                    if dim_lines.is_empty() {
                        p { class: "fin-muted", "No dimensions yet. Create one below to start tracking lines by a category such as branch or cost center." }
                    }
                    for (title, values) in dim_lines.clone() {
                        div { class: "fin-void",
                            p { class: "fin-void-title", "{title}" }
                            if values.is_empty() {
                                p { class: "fin-muted", "No active values returned." }
                            } else {
                                p { class: "fin-muted", "{values}" }
                            }
                        }
                    }
                }
            }
            if let Some(book) = &data {
                section { class: "fin-card", aria_label: "New dimension",
                    h2 { class: "fin-h2", "New dimension" }
                    {DimensionCreateView(port.clone(), book.access.clone(), done)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDueSchedule {
    input: DueScheduleDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueScheduleAttempt {
    key: String,
    input: DueScheduleDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueScheduleReceipt {
    scheduled: ScheduledDueDraft,
    input: DueScheduleDraft,
}

fn held_due_schedule_uncertain(
    held: Option<&PreparedDueSchedule>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_due_schedule_line(held: &PreparedDueSchedule) -> String {
    format!(
        "Result unknown: this due draft may already have been scheduled ({} run {}). Try again resends exactly this schedule under the same reference, so it cannot schedule twice. Terms are locked until this resolves — check the due drafts list, or reload, to see whether it landed before changing anything.",
        held.input.kind_label, held.input.input.run_on
    )
}

#[allow(non_snake_case)]
fn DueScheduleView(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    if access.can_write() {
        DueScheduleForm(port, access, done)
    } else {
        match due_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn DueScheduleForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut kind_sel = use_signal(|| "billing".to_owned());
    let mut source_in = use_signal(String::new);
    let mut run_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut input_in = use_signal(|| "{}".to_owned());
    let mut prepared = use_signal(|| None::<PreparedDueSchedule>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<DueScheduleAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<DueScheduleReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.schedule_due_draft(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(scheduled) => {
                latched_uncertain.set(false);
                receipt.set(Some(DueScheduleReceipt {
                    scheduled,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_due_drafts().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_due_schedule_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_due_schedule_line(held_item)));
            }
            return;
        }
        match build_due_schedule(
            &access_prepare,
            &kind_sel.read().clone(),
            &source_in.read().clone(),
            &run_in.read().clone(),
            &input_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| due_schedule_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedDueSchedule { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(DueScheduleAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let kind_now = kind_sel.read().clone();
    let source_now = source_in.read().clone();
    let run_now = run_in.read().clone();
    let reason_now = reason_in.read().clone();
    let input_now = input_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_due_schedule_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Schedule a due draft" }
            p { class: "fin-muted", "Scheduling plans one Company draft from the current active source edition. It requires finance.write — the server re-checks it and refuses changed or inactive sources. A reviewer decides retry or cancel on the pending draft afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This due draft was scheduled below. It appears in the list above as scheduled." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-due-kind", "Draft workflow" }
                select {
                    id: "fin-due-kind",
                    class: "fin-select",
                    value: "{kind_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        kind_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    for (value, label) in DUE_KINDS {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-due-source", "Source edition id" }
                input {
                    id: "fin-due-source",
                    class: "fin-input",
                    value: "{source_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        source_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-run", "Run date" }
                input {
                    id: "fin-due-run",
                    class: "fin-input",
                    value: "{run_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| {
                        run_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-reason", "Reason" }
                input {
                    id: "fin-due-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-due-input", "Draft input (JSON object)" }
                input {
                    id: "fin-due-input",
                    class: "fin-input",
                    value: "{input_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        input_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare due draft"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending due draft schedule…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared due draft" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Draft workflow" } dd { "{current.input.kind_label}" } }
                            div { class: "fin-field", dt { "Source" } dd { "{current.input.input.source_id}" } }
                            div { class: "fin-field", dt { "Run date" } dd { "{current.input.input.run_on}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                            div { class: "fin-field", dt { "Draft input" } dd { "{current.input.input.input_json}" } }
                        }
                        p { class: "fin-muted", "Scheduling uses the secure reference held for this draft. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Scheduling…" } else { "Schedule due draft" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh due drafts"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_due_schedule_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this schedule, so no due draft was created. Try again resends exactly this schedule under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh due drafts"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Due draft scheduled" }
                    p { class: "fin-balance-ok", role: "status", "{due_schedule_notice(&current_receipt.scheduled, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Draft workflow" } dd { "{current_receipt.input.kind_label}" } }
                        div { class: "fin-field", dt { "Source" } dd { "{current_receipt.input.input.source_id}" } }
                        div { class: "fin-field", dt { "Run date" } dd { "{current_receipt.input.input.run_on}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.scheduled.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.scheduled.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the due drafts record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The due draft was confirmed, but the due drafts could not be re-read ({error_line(error)}). Reopen the due drafts list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_due_schedule(&current_receipt.scheduled, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the scheduled due draft appears in the due drafts list with this source and run date." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the due drafts list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedDueDecision {
    input: DueDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueDecisionAttempt {
    key: String,
    input: DueDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DueDecisionReceipt {
    decided: DecidedDueDraft,
    input: DueDecisionDraft,
}

fn held_due_decision_uncertain(
    held: Option<&PreparedDueDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_due_decision_line(held: &PreparedDueDecision) -> String {
    format!(
        "Result unknown: this due draft {} may already have applied. Try again resends exactly this {} under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the due drafts list, or reload, to see whether it landed before changing anything.",
        if held.input.retry {
            "retry"
        } else {
            "cancellation"
        },
        if held.input.retry {
            "retry"
        } else {
            "cancellation"
        },
    )
}

#[allow(non_snake_case)]
fn DueDecisionView(
    port: Arc<dyn FinancePort>,
    draft: DueDraft,
    access: Access,
    done: Callback<()>,
) -> Element {
    if can_decide_due(&draft, &access) {
        DueDecisionForm(port, draft, access, done)
    } else {
        match due_decide_note(&draft, &access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn DueDecisionForm(
    port: Arc<dyn FinancePort>,
    draft: DueDraft,
    access: Access,
    done: Callback<()>,
) -> Element {
    let draft_id = draft.id.clone();
    let heading = format!("{} run {}", due_kind_label(&draft.kind), draft.run_on);
    let version = draft.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedDueDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<DueDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<DueDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    if a.input.retry {
                        p.retry_due_draft(
                            &a.input.draft_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    } else {
                        p.cancel_due_draft(
                            &a.input.draft_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    },
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(DueDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_due_drafts().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let draft_prepare = draft.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |retry: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_due_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_due_decision_line(held_item)));
            }
            return;
        }
        match build_due_decision(
            &draft_prepare,
            &access_prepare,
            retry,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| due_decision_key(retry, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedDueDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(DueDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_due_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this due draft" }
            p { class: "fin-muted", "Deciding applies to due draft {heading} (version {version}). It requires finance.write — the server re-checks it and refuses if the draft changed since it was loaded. Retry reopens the draft as scheduled; cancel closes it." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This due draft was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-due-decision-reason", "Decision reason" }
                input {
                    id: "fin-due-decision-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(true),
                            "Prepare retry"
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(false),
                            "Prepare cancel"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Due draft" } dd { "{heading}" } }
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.retry { "Retry" } else { "Cancel" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        p { class: "fin-muted", "Deciding uses the secure reference held for this prepared decision. Editing the reason discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else if current.input.retry { "Retry due draft" } else { "Cancel due draft" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh due draft"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_due_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the due draft is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh due draft"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{due_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Due draft" } dd { "{heading}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reason" } dd { "{current_receipt.input.reason}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the due drafts record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the due drafts could not be re-read ({error_line(error)}). Reopen this due draft before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_due_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the due draft record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this due draft before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Due draft {draft_id} decided." }
                }
            }
        }
    }
}

fn due_detail(draft: &DueDraft) -> Element {
    let reason = if draft.reason.is_empty() {
        "Not stated"
    } else {
        draft.reason.as_str()
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Draft workflow" } dd { "{due_kind_label(&draft.kind)}" } }
            div { class: "fin-field", dt { "Source" } dd { "{draft.source_id}" } }
            div { class: "fin-field", dt { "Run date" } dd { "{draft.run_on}" } }
            div { class: "fin-field", dt { "Status" } dd { "{draft.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{draft.version}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{reason}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn DueDrafts(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let drafts = use_resource(move || {
        let p = first.clone();
        async move { p.list_due_drafts().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = drafts.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (due_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = drafts;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = drafts;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Due drafts", &holding_slug)}
            section { class: "fin-card", aria_label: "Due drafts",
                h2 { class: "fin-h2", "Due drafts" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{due_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No due drafts yet" }
                        p { class: "fin-muted", "Scheduled Finance drafts will appear here as soon as they are planned." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Due draft",
                    match &data {
                        Some(page) => {
                            let draft = page.items.iter().find(|item| &item.id == id);
                            rsx! {
                                match draft {
                                    Some(found) => rsx! {
                                        h2 { class: "fin-h2", "Due draft {due_kind_label(&found.kind)} run {found.run_on}" }
                                        div { {due_detail(found)} }
                                        {DueDecisionView(port.clone(), found.clone(), page.access.clone(), done)}
                                    },
                                    None => not_found("Due draft not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Due draft not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New due draft",
                    h2 { class: "fin-h2", "New due draft" }
                    {DueScheduleView(port.clone(), page.access.clone(), done)}
                }
            }
        }
    }
}

fn adjustment_detail(adjustment: &BookAdjustment) -> Element {
    let journal = adjustment.journal_id.as_deref().unwrap_or("Not posted");
    let reversal = adjustment
        .reversal_journal_id
        .as_deref()
        .unwrap_or("Not reversed");
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Primary journal" } dd { "{adjustment.primary_journal_id}" } }
            div { class: "fin-field", dt { "Chart" } dd { "{adjustment.chart_id}" } }
            div { class: "fin-field", dt { "Source version" } dd { "{adjustment.source_version}" } }
            div { class: "fin-field", dt { "Status" } dd { "{adjustment.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{adjustment.version}" } }
            div { class: "fin-field", dt { "Adjustment journal" } dd { "{journal}" } }
            div { class: "fin-field", dt { "Reversal journal" } dd { "{reversal}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{adjustment.reason}" } }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAdjustmentPrepare {
    input: AdjustmentPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentPrepareAttempt {
    key: String,
    input: AdjustmentPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentPrepareReceipt {
    prepared: PreparedBookAdjustment,
    input: AdjustmentPrepareDraft,
}

fn held_adjustment_prepare_uncertain(
    held: Option<&PreparedAdjustmentPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_adjustment_prepare_line(held: &PreparedAdjustmentPrepare) -> String {
    format!(
        "Result unknown: this book adjustment for {} may already have been prepared. Try again resends exactly this adjustment under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the book adjustments list, or reload, to see whether it landed before changing anything.",
        held.input.input.primary_journal_id
    )
}

fn AdjustmentPrepareView(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    if access.can_write() {
        AdjustmentPrepareForm(port, access, done)
    } else {
        match adjustment_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AdjustmentPrepareForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    done: Callback<()>,
) -> Element {
    let mut chart_in = use_signal(String::new);
    let mut period_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut primary_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut lines_sig = use_signal(|| vec![LineForm::blank(), LineForm::blank()]);
    let mut prepared = use_signal(|| None::<PreparedAdjustmentPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AdjustmentPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AdjustmentPrepareReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_book_adjustment(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_adj) => {
                latched_uncertain.set(false);
                receipt.set(Some(AdjustmentPrepareReceipt {
                    prepared: prepared_adj,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_book_adjustments().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_adjustment_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_adjustment_prepare_line(held_item)));
            }
            return;
        }
        match build_adjustment_prepare(
            &access_prepare,
            &chart_in.read().clone(),
            &period_in.read().clone(),
            &date_in.read().clone(),
            &primary_in.read().clone(),
            &reason_in.read().clone(),
            &lines_sig.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| adjustment_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAdjustmentPrepare { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AdjustmentPrepareAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let add_line = Callback::new(move |_: ()| {
        if attempt.read().is_some() || *latched_uncertain.read() {
            return;
        }
        let mut rows = lines_sig.write();
        if rows.len() < 500 {
            rows.push(LineForm::blank());
        }
        drop(rows);
        reset_prepared.call(());
    });
    let chart_now = chart_in.read().clone();
    let period_now = period_in.read().clone();
    let date_now = date_in.read().clone();
    let primary_now = primary_in.read().clone();
    let reason_now = reason_in.read().clone();
    let lines_now = lines_sig.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_adjustment_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let totals = form_totals(&lines_now);
    let balance_text = totals
        .map(|(debit, _)| format!("Debits and credits balance at {}.", money(debit, "")))
        .unwrap_or_default();
    let totals_text = totals
        .map(|(debit, credit)| {
            format!(
                "Debits {} · Credits {}",
                money(debit, ""),
                money(credit, "")
            )
        })
        .unwrap_or_default();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a book adjustment" }
            p { class: "fin-muted", "Preparing drafts secondary-book lines against one posted primary journal. It requires finance.write — the server re-checks the chart, period, source journal and accounts and refuses changed evidence. A reviewer posts or rejects the draft afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book adjustment was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-adj-chart", "Secondary chart id" }
                input {
                    id: "fin-adj-chart",
                    class: "fin-input",
                    value: "{chart_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        chart_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-period", "Period id" }
                input {
                    id: "fin-adj-period",
                    class: "fin-input",
                    value: "{period_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        period_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-date", "Entry date" }
                input {
                    id: "fin-adj-date",
                    class: "fin-input",
                    value: "{date_now}",
                    placeholder: "YYYY-MM-DD",
                    disabled: busy || locked,
                    oninput: move |event| {
                        date_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-primary", "Primary journal id" }
                input {
                    id: "fin-adj-primary",
                    class: "fin-input",
                    value: "{primary_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        primary_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-adj-reason", "Reason" }
                input {
                    id: "fin-adj-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                for (index, line) in lines_now.clone().iter().enumerate() {
                    div { class: "fin-line", key: "{index}",
                        div { class: "fin-line-head",
                            span { class: "fin-line-title", "Line {index + 1}" }
                            button {
                                class: "fin-remove",
                                disabled: busy || locked || lines_now.len() <= 2,
                                aria_label: "Remove line {index + 1}",
                                onclick: move |_| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if index < rows.len() {
                                            rows.remove(index);
                                        }
                                    }
                                    reset_prepared.call(());
                                },
                                "Remove"
                            }
                        }
                        label { class: "fin-label", r#for: "fin-adj-line-account-{index}", "Account id" }
                        input {
                            id: "fin-adj-line-account-{index}",
                            class: "fin-input",
                            value: "{line.account_id}",
                            disabled: busy || locked,
                            oninput: move |event| {
                                {
                                    let mut rows = lines_sig.write();
                                    if let Some(row) = rows.get_mut(index) {
                                        row.account_id = event.value();
                                    }
                                }
                                reset_prepared.call(());
                            },
                        }
                        div { class: "fin-line-grid",
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-desc-{index}", "Description" }
                                input {
                                    id: "fin-adj-line-desc-{index}",
                                    class: "fin-input",
                                    value: "{line.description}",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.description = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-debit-{index}", "Debit" }
                                input {
                                    id: "fin-adj-line-debit-{index}",
                                    class: "fin-input",
                                    inputmode: "decimal",
                                    value: "{line.debit}",
                                    placeholder: "0.00",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.debit = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {
                                label { class: "fin-label", r#for: "fin-adj-line-credit-{index}", "Credit" }
                                input {
                                    id: "fin-adj-line-credit-{index}",
                                    class: "fin-input",
                                    inputmode: "decimal",
                                    value: "{line.credit}",
                                    placeholder: "0.00",
                                    disabled: busy || locked,
                                    oninput: move |event| {
                                        {
                                            let mut rows = lines_sig.write();
                                            if let Some(row) = rows.get_mut(index) {
                                                row.credit = event.value();
                                            }
                                        }
                                        reset_prepared.call(());
                                    },
                                }
                            }
                            div {}
                        }
                    }
                }
                button {
                    class: "fin-btn fin-btn-ghost",
                    disabled: busy || locked || lines_now.len() >= 500,
                    onclick: move |_| add_line.call(()),
                    "Add line"
                }
                if let Some((debit, credit)) = totals {
                    if debit > 0 && debit == credit {
                        p { class: "fin-balance-ok", role: "status", aria_live: "polite", "{balance_text}" }
                    } else {
                        p { class: "fin-totals", aria_live: "polite", "{totals_text}" }
                    }
                } else {
                    p { class: "fin-muted", "Amounts use at most two decimal places." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare book adjustment"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending book adjustment…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared book adjustment" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Primary journal" } dd { "{current.input.input.primary_journal_id}" } }
                            div { class: "fin-field", dt { "Chart" } dd { "{current.input.input.chart_id}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.input.entry_date}" } }
                            div { class: "fin-field", dt { "Lines" } dd { "{current.input.input.lines.len()}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this adjustment. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare book adjustment" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh book adjustments"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_adjustment_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this adjustment, so no draft was created. Try again resends exactly this adjustment under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh book adjustments"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Book adjustment prepared" }
                    p { class: "fin-balance-ok", role: "status", "{adjustment_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Primary journal" } dd { "{current_receipt.input.input.primary_journal_id}" } }
                        div { class: "fin-field", dt { "Chart" } dd { "{current_receipt.input.input.chart_id}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the book adjustments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The book adjustment was prepared, but the book adjustments could not be re-read ({error_line(error)}). Reopen the book adjustments list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_adjustment_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared book adjustment appears in the list with this source." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the book adjustments list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AdjustmentActionKind {
    Post,
    Reject,
    Reverse,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAdjustmentAction {
    kind: AdjustmentActionKind,
    decision: Option<AdjustmentDecisionDraft>,
    reverse: Option<AdjustmentReverseDraft>,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentActionAttempt {
    key: String,
    prepared: PreparedAdjustmentAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AdjustmentActionResult {
    Decided(Result<DecidedBookAdjustment, FinanceError>),
    Reversed(Result<ReversedBookAdjustment, FinanceError>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AdjustmentActionReceipt {
    kind: AdjustmentActionKind,
    decided: Option<(DecidedBookAdjustment, AdjustmentDecisionDraft)>,
    reversed: Option<(ReversedBookAdjustment, AdjustmentReverseDraft)>,
}

fn adjustment_action_label(kind: AdjustmentActionKind) -> &'static str {
    match kind {
        AdjustmentActionKind::Post => "posting",
        AdjustmentActionKind::Reject => "rejection",
        AdjustmentActionKind::Reverse => "reversal",
    }
}

fn held_adjustment_action_uncertain(
    held: Option<&PreparedAdjustmentAction>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_adjustment_action_line(held: &PreparedAdjustmentAction) -> String {
    format!(
        "Result unknown: this book adjustment {} may already have applied. Try again resends exactly this {} under the same reference, so it cannot apply twice. Terms are locked until this resolves — check the book adjustments list, or reload, to see whether it landed before changing anything.",
        adjustment_action_label(held.kind),
        adjustment_action_label(held.kind)
    )
}

fn AdjustmentActionView(
    port: Arc<dyn FinancePort>,
    adjustment: BookAdjustment,
    access: Access,
    done: Callback<()>,
) -> Element {
    if can_decide_adjustment(&adjustment, &access) || can_reverse_adjustment(&adjustment, &access) {
        AdjustmentActionForm(port, adjustment, access, done)
    } else {
        let note = if adjustment.status == "posted" {
            adjustment_reverse_note(&adjustment, &access)
        } else {
            adjustment_decide_note(&adjustment, &access)
        };
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AdjustmentActionForm(
    port: Arc<dyn FinancePort>,
    adjustment: BookAdjustment,
    access: Access,
    done: Callback<()>,
) -> Element {
    let adjustment_id = adjustment.id.clone();
    let heading = format!("for {}", adjustment.primary_journal_id);
    let version = adjustment.version;
    let is_draft = adjustment.status == "draft";
    let mut reason_in = use_signal(String::new);
    let mut period_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAdjustmentAction>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AdjustmentActionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AdjustmentActionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let key = a.key.clone();
                    let outcome = match a.prepared.kind {
                        AdjustmentActionKind::Post => {
                            let d = a.prepared.decision.clone().expect("post draft");
                            AdjustmentActionResult::Decided(
                                p.post_book_adjustment(
                                    &d.adjustment_id,
                                    d.expected_version,
                                    &d.reason,
                                    &key,
                                )
                                .await,
                            )
                        }
                        AdjustmentActionKind::Reject => {
                            let d = a.prepared.decision.clone().expect("reject draft");
                            AdjustmentActionResult::Decided(
                                p.reject_book_adjustment(
                                    &d.adjustment_id,
                                    d.expected_version,
                                    &d.reason,
                                    &key,
                                )
                                .await,
                            )
                        }
                        AdjustmentActionKind::Reverse => {
                            let r = a.prepared.reverse.clone().expect("reverse draft");
                            AdjustmentActionResult::Reversed(
                                p.reverse_book_adjustment(
                                    &r.adjustment_id,
                                    r.expected_version,
                                    &r.reason,
                                    &r.period_id,
                                    &r.entry_date,
                                    &key,
                                )
                                .await,
                            )
                        }
                    };
                    Some((key, outcome))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        let (receipt_value, error_value) = match result {
            AdjustmentActionResult::Decided(Ok(decided)) => (
                Some(AdjustmentActionReceipt {
                    kind: current.prepared.kind,
                    decided: Some((
                        decided,
                        current.prepared.decision.clone().expect("decision"),
                    )),
                    reversed: None,
                }),
                None,
            ),
            AdjustmentActionResult::Reversed(Ok(reversed)) => (
                Some(AdjustmentActionReceipt {
                    kind: current.prepared.kind,
                    decided: None,
                    reversed: Some((reversed, current.prepared.reverse.clone().expect("reverse"))),
                }),
                None,
            ),
            AdjustmentActionResult::Decided(Err(error)) => (None, Some(error)),
            AdjustmentActionResult::Reversed(Err(error)) => (None, Some(error)),
        };
        match (receipt_value, error_value) {
            (Some(value), None) => {
                latched_uncertain.set(false);
                receipt.set(Some(value));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            (None, Some(error)) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
            _ => {}
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_book_adjustments().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let adjustment_prepare = adjustment.clone();
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |kind: AdjustmentActionKind| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_adjustment_action_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_adjustment_action_line(held_item)));
            }
            return;
        }
        let reason_now = reason_in.read().clone();
        let built = match kind {
            AdjustmentActionKind::Post => {
                build_adjustment_decision(&adjustment_prepare, &access_prepare, true, &reason_now)
                    .map(|d| (Some(d), None))
            }
            AdjustmentActionKind::Reject => {
                build_adjustment_decision(&adjustment_prepare, &access_prepare, false, &reason_now)
                    .map(|d| (Some(d), None))
            }
            AdjustmentActionKind::Reverse => build_adjustment_reverse(
                &adjustment_prepare,
                &access_prepare,
                &reason_now,
                &period_in.read().clone(),
                &date_in.read().clone(),
            )
            .map(|d| (None, Some(d))),
        };
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok((decision, reverse)) => {
                let nonce_key = erpx_client::new_intent_nonce().and_then(|nonce| match kind {
                    AdjustmentActionKind::Post => adjustment_decision_key(true, &nonce),
                    AdjustmentActionKind::Reject => adjustment_decision_key(false, &nonce),
                    AdjustmentActionKind::Reverse => adjustment_reverse_key(&nonce),
                });
                match nonce_key {
                    Some(key) => {
                        prepared.set(Some(PreparedAdjustmentAction {
                            kind,
                            decision,
                            reverse,
                            key,
                        }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AdjustmentActionAttempt {
            key: current.key.clone(),
            prepared: current,
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let period_now = period_in.read().clone();
    let date_now = date_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_adjustment_action_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let prepared_reason = prepared_now
        .as_ref()
        .and_then(|current| current.decision.as_ref().map(|d| d.reason.clone()))
        .or_else(|| {
            prepared_now
                .as_ref()
                .and_then(|current| current.reverse.as_ref().map(|d| d.reason.clone()))
        })
        .unwrap_or_default();
    let prepared_version = prepared_now
        .as_ref()
        .and_then(|current| current.decision.as_ref().map(|d| d.expected_version))
        .or_else(|| {
            prepared_now
                .as_ref()
                .and_then(|current| current.reverse.as_ref().map(|d| d.expected_version))
        })
        .unwrap_or(version);
    let prepared_period = prepared_now
        .as_ref()
        .and_then(|current| current.reverse.as_ref().map(|d| d.period_id.clone()))
        .unwrap_or_default();
    let prepared_date = prepared_now
        .as_ref()
        .and_then(|current| current.reverse.as_ref().map(|d| d.entry_date.clone()))
        .unwrap_or_default();
    let receipt_notice = receipt_now.as_ref().map(|current| match &current.reversed {
        Some((reversed, draft)) => adjustment_reverse_notice(reversed, draft),
        None => {
            let (decided, draft) = current.decided.as_ref().expect("decision receipt");
            adjustment_decision_notice(decided, draft)
        }
    });
    let receipt_confirm = receipt_now
        .as_ref()
        .and_then(|current| match (*receipt_got).as_ref() {
            Some(Some(Ok(found))) => Some(match &current.reversed {
                Some((reversed, draft)) => confirm_adjustment_reverse(reversed, draft, found),
                None => {
                    let (decided, draft) = current.decided.as_ref().expect("decision receipt");
                    confirm_adjustment_decision(decided, draft, found)
                }
            }),
            _ => None,
        });
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this book adjustment" }
            p { class: "fin-muted", "Acting applies to book adjustment {adjustment_id} {heading} (version {version}). It requires finance.approve — the server re-checks it and refuses if the adjustment changed since it was loaded. Posting writes the secondary-book journal; reversing a posted adjustment writes the owned reversal." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This book adjustment was acted on below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-adj-action-reason", "Decision reason" }
                input {
                    id: "fin-adj-action-reason",
                    class: "fin-input",
                    value: "{reason_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        reason_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if !is_draft {
                    label { class: "fin-label", r#for: "fin-adj-action-period", "Reversal period id" }
                    input {
                        id: "fin-adj-action-period",
                        class: "fin-input",
                        value: "{period_now}",
                        disabled: busy || locked,
                        oninput: move |event| {
                            period_in.set(event.value());
                            reset_prepared.call(());
                        },
                    }
                    label { class: "fin-label", r#for: "fin-adj-action-date", "Reversal entry date" }
                    input {
                        id: "fin-adj-action-date",
                        class: "fin-input",
                        value: "{date_now}",
                        placeholder: "YYYY-MM-DD",
                        disabled: busy || locked,
                        oninput: move |event| {
                            date_in.set(event.value());
                            reset_prepared.call(());
                        },
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if is_draft {
                            button {
                                class: "fin-btn",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Post),
                                "Prepare post"
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Reject),
                                "Prepare reject"
                            }
                        } else {
                            button {
                                class: "fin-btn",
                                disabled: busy || locked,
                                onclick: move |_| prepare_cb.call(AdjustmentActionKind::Reverse),
                                "Prepare reversal"
                            }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared action" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Book adjustment" } dd { "{adjustment_id} {heading}" } }
                            div { class: "fin-field", dt { "Action" } dd { "{adjustment_action_label(current.kind)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{prepared_reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{prepared_version}" } }
                            if current.kind == AdjustmentActionKind::Reverse {
                                div { class: "fin-field", dt { "Reversal period" } dd { "{prepared_period}" } }
                                div { class: "fin-field", dt { "Reversal date" } dd { "{prepared_date}" } }
                            }
                        }
                        p { class: "fin-muted", "Acting uses the secure reference held for this prepared action. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Sending…" } else { match current.kind {
                                    AdjustmentActionKind::Post => "Post book adjustment",
                                    AdjustmentActionKind::Reject => "Reject book adjustment",
                                    AdjustmentActionKind::Reverse => "Reverse book adjustment",
                                } }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh book adjustment"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_adjustment_action_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this action, so the book adjustment is unchanged. Try again resends exactly this action under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| submit_cb.call(()),
                                            "Try again"
                                        }
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            onclick: move |_| refresh_cb.call(()),
                                            "Refresh book adjustment"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Book adjustment acted on" }
                    if let Some(notice) = &receipt_notice {
                        p { class: "fin-balance-ok", role: "status", "{notice}" }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the book adjustments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The book adjustment was acted on, but the book adjustments could not be re-read ({error_line(error)}). Reopen the book adjustments list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(_found))) => match &receipt_confirm {
                            Some(Ok(())) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the book adjustment appears in the list with this outcome." }
                            },
                            Some(Err(message)) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the book adjustments list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                            None => rsx! {},
                        },
                    }
                    p { class: "fin-muted", "Action {adjustment_action_label(current_receipt.kind)} confirmed for book adjustment {adjustment_id}." }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BookAdjustments(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let adjustments = use_resource(move || {
        let p = first.clone();
        async move { p.list_book_adjustments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = adjustments.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (adjustment_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = adjustments;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = adjustments;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Book adjustments", &holding_slug)}
            section { class: "fin-card", aria_label: "Book adjustments",
                h2 { class: "fin-h2", "Book adjustments" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{adjustment_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No book adjustments yet" }
                        p { class: "fin-muted", "Secondary-book corrections will appear here as soon as they are prepared." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Book adjustment",
                    match &data {
                        Some(page) => {
                            let found = page.items.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => rsx! {
                                        h2 { class: "fin-h2", "Book adjustment for {item.primary_journal_id}" }
                                        div { {adjustment_detail(item)} }
                                        {AdjustmentActionView(port.clone(), item.clone(), page.access.clone(), done)}
                                    },
                                    None => not_found("Book adjustment not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Book adjustment not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New book adjustment",
                    h2 { class: "fin-h2", "New book adjustment" }
                    {AdjustmentPrepareView(port.clone(), page.access.clone(), done)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAccrualCreate {
    input: AccrualCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualCreateAttempt {
    key: String,
    input: AccrualCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualCreateReceipt {
    created: CreatedAccrual,
    input: AccrualCreateDraft,
}

fn held_accrual_create_uncertain(
    held: Option<&PreparedAccrualCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_accrual_create_line(held: &PreparedAccrualCreate) -> String {
    format!(
        "Result unknown: this accrual schedule ({}) may already have been created. Try again resends exactly this schedule under the same reference, so it cannot create twice. Terms are locked until this resolves — check the accrual list, or reload, to see whether it landed before changing anything.",
        held.input.input.description
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAccrualDecision {
    input: AccrualDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualDecisionAttempt {
    key: String,
    input: AccrualDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualDecisionReceipt {
    decided: DecidedAccrual,
    input: AccrualDecisionDraft,
}

fn held_accrual_decision_uncertain(
    held: Option<&PreparedAccrualDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_accrual_decision_line(held: &PreparedAccrualDecision) -> String {
    format!(
        "Result unknown: this accrual schedule decision ({}) may already have applied. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the accrual list, or reload, to see whether it landed before changing anything.",
        if held.input.approve {
            "approve"
        } else {
            "cancel"
        }
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAccrualPrepare {
    input: AccrualPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualPrepareAttempt {
    key: String,
    input: AccrualPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualPrepareReceipt {
    prepared: PreparedAccrualRun,
    input: AccrualPrepareDraft,
}

fn held_accrual_prepare_uncertain(
    held: Option<&PreparedAccrualPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_accrual_prepare_line(held: &PreparedAccrualPrepare) -> String {
    format!(
        "Result unknown: this accrual run for {} may already have been prepared. Try again resends exactly this prepare under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the accrual runs, or reload, to see whether it landed before changing anything.",
        held.input.description
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedAccrualPost {
    input: AccrualPostDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualPostAttempt {
    key: String,
    input: AccrualPostDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccrualPostReceipt {
    posted: PostedAccrualRun,
    input: AccrualPostDraft,
}

fn held_accrual_post_uncertain(
    held: Option<&PreparedAccrualPost>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_accrual_post_line(held: &PreparedAccrualPost) -> String {
    format!(
        "Result unknown: this accrual run post ({}) may already have applied. Try again resends exactly this post under the same reference, so it cannot post twice. Terms are locked until this resolves — check the accrual runs, or reload, to see whether it landed before changing anything.",
        held.input.period_start
    )
}

fn AccrualCreateView(
    port: Arc<dyn FinancePort>,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        AccrualCreateForm(port, workspace, done)
    } else {
        match accrual_write_note(&workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AccrualCreateForm(
    port: Arc<dyn FinancePort>,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    let accounts = workspace.accounts.clone();
    let mut description_in = use_signal(String::new);
    let mut debit_in = use_signal(String::new);
    let mut credit_in = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut total_in = use_signal(String::new);
    let mut start_in = use_signal(String::new);
    let mut end_in = use_signal(String::new);
    let mut frequency_in = use_signal(|| "monthly".to_owned());
    let mut prepared = use_signal(|| None::<PreparedAccrualCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AccrualCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AccrualCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_accrual(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(AccrualCreateReceipt {
                    created,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accrual_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = workspace.access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_accrual_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_accrual_create_line(held_item)));
            }
            return;
        }
        match build_accrual_create(
            &access_prepare,
            &debit_in.read().clone(),
            &credit_in.read().clone(),
            &currency_in.read().clone(),
            &total_in.read().clone(),
            &start_in.read().clone(),
            &end_in.read().clone(),
            &frequency_in.read().clone(),
            &description_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| accrual_create_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedAccrualCreate { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AccrualCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let description_now = description_in.read().clone();
    let debit_now = debit_in.read().clone();
    let credit_now = credit_in.read().clone();
    let currency_now = currency_in.read().clone();
    let total_now = total_in.read().clone();
    let start_now = start_in.read().clone();
    let end_now = end_in.read().clone();
    let frequency_now = frequency_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_accrual_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare an accrual schedule" }
            p { class: "fin-muted", "Preparing creates a draft schedule over the chosen active accounts. It requires finance.write — the server re-checks the accounts, currency and range. A different reviewer approves it afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This accrual schedule was created below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-accrual-desc", "Description" }
                input { id: "fin-accrual-desc", class: "fin-input", value: "{description_now}", disabled: busy || locked,
                    oninput: move |event| { description_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-accrual-debit", "Debit account" }
                select { id: "fin-accrual-debit", class: "fin-select", value: "{debit_now}", disabled: busy || locked,
                    onchange: move |event| { debit_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an account" }
                    for account in accounts.clone() {
                        option { key: "debit-{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-accrual-credit", "Credit account" }
                select { id: "fin-accrual-credit", class: "fin-select", value: "{credit_now}", disabled: busy || locked,
                    onchange: move |event| { credit_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an account" }
                    for account in accounts.clone() {
                        option { key: "credit-{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-accrual-currency", "Currency" }
                input { id: "fin-accrual-currency", class: "fin-input", value: "{currency_now}", placeholder: "THB", disabled: busy || locked,
                    oninput: move |event| { currency_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-accrual-total", "Total" }
                input { id: "fin-accrual-total", class: "fin-input", value: "{total_now}", placeholder: "0.00", disabled: busy || locked,
                    oninput: move |event| { total_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-accrual-start", "Start date" }
                input { id: "fin-accrual-start", class: "fin-input", value: "{start_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-accrual-end", "End date" }
                input { id: "fin-accrual-end", class: "fin-input", value: "{end_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { end_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-accrual-frequency", "Frequency" }
                select { id: "fin-accrual-frequency", class: "fin-select", value: "{frequency_now}", disabled: busy || locked,
                    onchange: move |event| { frequency_in.set(event.value()); reset_prepared.call(()); },
                    for (value, label) in ACCRUAL_FREQUENCIES {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                if accounts.is_empty() {
                    p { class: "fin-muted", "No active accounts are available, so no schedule can be prepared yet." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare schedule" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending accrual schedule…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared accrual schedule" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Description" } dd { "{current.input.input.description}" } }
                            div { class: "fin-field", dt { "Debit account" } dd { "{accrual_account_label(&workspace, &current.input.input.debit_account_id)}" } }
                            div { class: "fin-field", dt { "Credit account" } dd { "{accrual_account_label(&workspace, &current.input.input.credit_account_id)}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.input.currency}" } }
                            div { class: "fin-field", dt { "Total" } dd { "{current.input.input.total}" } }
                            div { class: "fin-field", dt { "Start date" } dd { "{current.input.input.start_date}" } }
                            div { class: "fin-field", dt { "End date" } dd { "{current.input.input.end_date}" } }
                            div { class: "fin-field", dt { "Frequency" } dd { "{accrual_frequency_label(&current.input.input.frequency)}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this schedule. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Creating…" } else { "Create accrual schedule" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_accrual_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this schedule, so none was created. Try again resends exactly this schedule under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Accrual schedule created" }
                    p { class: "fin-balance-ok", role: "status", "{accrual_create_notice(&current_receipt.created, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Description" } dd { "{current_receipt.input.input.description}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.created.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.created.version}" } }
                        div { class: "fin-field", dt { "Periods" } dd { "{current_receipt.created.period_count}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the accrual list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The schedule was confirmed, but the accruals could not be re-read ({error_line(error)}). Reopen the accruals list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_accrual_create(&current_receipt.created, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the created draft appears in the accrual list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the accruals list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn AccrualDecisionView(
    port: Arc<dyn FinancePort>,
    schedule: AccrualSchedule,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    if can_approve_accrual(&schedule, &workspace) || can_cancel_accrual(&schedule, &workspace) {
        AccrualDecisionForm(port, schedule, workspace, done)
    } else {
        let note = accrual_approve_note(&schedule, &workspace)
            .or_else(|| accrual_cancel_note(&schedule, &workspace));
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AccrualDecisionForm(
    port: Arc<dyn FinancePort>,
    schedule: AccrualSchedule,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    let schedule_id = schedule.id.clone();
    let description = schedule.description.clone();
    let version = schedule.version;
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAccrualDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AccrualDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AccrualDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    if a.input.approve {
                        p.approve_accrual(
                            &a.input.schedule_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    } else {
                        p.cancel_accrual(
                            &a.input.schedule_id,
                            a.input.expected_version,
                            &a.input.reason,
                            &a.key,
                        )
                        .await
                    },
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(AccrualDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accrual_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let schedule_prepare = schedule.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |approve: bool| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_accrual_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_accrual_decision_line(held_item)));
            }
            return;
        }
        match build_accrual_decision(
            &schedule_prepare,
            &workspace_prepare,
            approve,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| accrual_decision_key(approve, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAccrualDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AccrualDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_accrual_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let approve_ok = can_approve_accrual(&schedule, &workspace);
    let cancel_ok = can_cancel_accrual(&schedule, &workspace);
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this accrual schedule" }
            p { class: "fin-muted", "Approving needs finance.approve by a reviewer other than the creator; cancelling needs finance.write. The server re-checks the permission for the chosen action and refuses a schedule that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This schedule was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-accrual-decision-reason", "Decision reason" }
                input { id: "fin-accrual-decision-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if approve_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(true), "Prepare approval" }
                        }
                        if cancel_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call(false), "Prepare cancel" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Schedule" } dd { "{description}" } }
                            div { class: "fin-field", dt { "Decision" } dd { if current.input.approve { "Approve" } else { "Cancel" } } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else if current.input.approve { "Approve schedule" } else { "Cancel schedule" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_accrual_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the schedule is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{accrual_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Schedule" } dd { "{description}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reason" } dd { "{current_receipt.input.reason}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the accrual list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the accruals could not be re-read ({error_line(error)}). Reopen this schedule before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_accrual_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the accrual record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this schedule before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                    p { class: "fin-muted", "Accrual schedule {schedule_id} (version {version}) decided." }
                }
            }
        }
    }
}

fn AccrualPrepareView(
    port: Arc<dyn FinancePort>,
    schedule: AccrualSchedule,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    if can_prepare_accrual(&schedule, &workspace) {
        AccrualPrepareForm(port, schedule, workspace, done)
    } else {
        match accrual_prepare_note(&schedule, &workspace) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AccrualPrepareForm(
    port: Arc<dyn FinancePort>,
    schedule: AccrualSchedule,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    let description = schedule.description.clone();
    let mut prepared = use_signal(|| None::<PreparedAccrualPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AccrualPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AccrualPrepareReceipt>);
    let prepare_port = port.clone();
    let prepare_res = use_resource(move || {
        let p = prepare_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_accrual_run(&a.input.schedule_id, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*prepare_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_run) => {
                latched_uncertain.set(false);
                receipt.set(Some(AccrualPrepareReceipt {
                    prepared: prepared_run,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accrual_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let schedule_prepare = schedule.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_accrual_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_accrual_prepare_line(held_item)));
            }
            return;
        }
        match build_accrual_prepare(&schedule_prepare, &workspace_prepare) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| accrual_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedAccrualPrepare { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AccrualPrepareAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_accrual_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare the next accrual run" }
            p { class: "fin-muted", "Preparing drafts the next period journal for this active schedule. It requires finance.write — the server re-checks the schedule, the remaining periods and the open period. A different reviewer posts the run afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This accrual run was prepared below. It appears with this schedule as prepared." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() && prepared_now.is_none() {
                div { class: "fin-void-actions",
                    button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare run" }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending accrual run request…" }
            }
            if let Some(current) = &prepared_now {
                if receipt_now.is_none() {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared accrual run" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Schedule" } dd { "{description}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare accrual run" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_accrual_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this prepare, so no run was created. Try again resends exactly this prepare under the same reference." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Accrual run prepared" }
                    p { class: "fin-balance-ok", role: "status", "{accrual_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Schedule" } dd { "{description}" } }
                        div { class: "fin-field", dt { "Period" } dd { "{current_receipt.prepared.period_start} to {current_receipt.prepared.period_end}" } }
                        div { class: "fin-field", dt { "Amount" } dd { "{money(current_receipt.prepared.amount_minor, &schedule.currency)}" } }
                        div { class: "fin-field", dt { "Journal" } dd { "{current_receipt.prepared.journal_id}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the accrual runs…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The run was confirmed, but the accruals could not be re-read ({error_line(error)}). Reopen this schedule before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_accrual_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared run appears with this schedule." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this schedule before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn AccrualPostView(
    port: Arc<dyn FinancePort>,
    run: AccrualRun,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    if can_post_accrual(&run, &workspace) {
        AccrualPostForm(port, run, workspace, done)
    } else {
        match accrual_post_note(&run, &workspace) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn AccrualPostForm(
    port: Arc<dyn FinancePort>,
    run: AccrualRun,
    workspace: AccrualWorkspace,
    done: Callback<()>,
) -> Element {
    let period = run.period_start.clone();
    let amount = money(run.amount_minor, &run.currency);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedAccrualPost>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<AccrualPostAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<AccrualPostReceipt>);
    let post_port = port.clone();
    let post_res = use_resource(move || {
        let p = post_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.post_accrual_run(
                        &a.input.run_id,
                        a.input.expected_version,
                        &a.input.reason,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*post_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(posted) => {
                latched_uncertain.set(false);
                receipt.set(Some(AccrualPostReceipt {
                    posted,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_accrual_workspace().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let run_prepare = run.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_accrual_post_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_accrual_post_line(held_item)));
            }
            return;
        }
        match build_accrual_post(&run_prepare, &workspace_prepare, &reason_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| accrual_post_key(&nonce)) {
                    Some(key) => {
                        prepared.set(Some(PreparedAccrualPost { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(AccrualPostAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_accrual_post_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Post this accrual run" }
            p { class: "fin-muted", "Posting applies the prepared period journal ({period}, {amount}). It needs finance.approve by a reviewer other than the preparer — the server re-checks the run, schedule and open period." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This accrual run was posted below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-accrual-post-reason", "Posting reason" }
                input { id: "fin-accrual-post-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare post" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending accrual post…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared accrual post" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.period_start} to {current.input.period_end}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Journal" } dd { "{current.input.journal_id}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Posting…" } else { "Post accrual run" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_accrual_post_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this post, so the run is unchanged. Try again resends exactly this post under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh accruals" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Accrual run posted" }
                    p { class: "fin-balance-ok", role: "status", "{accrual_post_notice(&current_receipt.posted, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Period" } dd { "{current_receipt.input.period_start}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.posted.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.posted.version}" } }
                        div { class: "fin-field", dt { "Journal" } dd { "{current_receipt.posted.journal_id}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the accrual runs…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The post was confirmed, but the accruals could not be re-read ({error_line(error)}). Reopen this run before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_accrual_post(&current_receipt.posted, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the accrual run record carries this post." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this run before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn accrual_schedule_detail(schedule: &AccrualSchedule, workspace: &AccrualWorkspace) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Description" } dd { "{schedule.description}" } }
            div { class: "fin-field", dt { "Debit account" } dd { "{accrual_account_label(workspace, &schedule.debit_account_id)}" } }
            div { class: "fin-field", dt { "Credit account" } dd { "{accrual_account_label(workspace, &schedule.credit_account_id)}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(schedule.total_minor, &schedule.currency)}" } }
            div { class: "fin-field", dt { "Schedule" } dd { "{schedule.start_date} to {schedule.end_date}" } }
            div { class: "fin-field", dt { "Next run" } dd { "{schedule.next_run_date}" } }
            div { class: "fin-field", dt { "Frequency" } dd { "{accrual_frequency_label(&schedule.frequency)}" } }
            div { class: "fin-field", dt { "Status" } dd { "{schedule.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{schedule.version}" } }
        }
    }
}

fn accrual_run_detail(run: &AccrualRun) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Period" } dd { "{run.period_start} to {run.period_end}" } }
            div { class: "fin-field", dt { "Amount" } dd { "{money(run.amount_minor, &run.currency)}" } }
            div { class: "fin-field", dt { "Journal" } dd { "{run.journal_id}" } }
            div { class: "fin-field", dt { "Status" } dd { "{run.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{run.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn Accruals(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let workspace_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_accrual_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(page) => (accrual_rows(page), Some(page.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Accruals", &holding_slug)}
            section { class: "fin-card", aria_label: "Accrual schedules",
                h2 { class: "fin-h2", "Accrual schedules" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{accrual_summary(page)}" }
                }
                if !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No accrual schedules yet" }
                        p { class: "fin-muted", "Recurring accruals will appear here as soon as a schedule is prepared." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Accrual schedule",
                    match &data {
                        Some(page) => {
                            let found = page.schedules.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => {
                                        let runs = accrual_runs_for(page, &item.id);
                                        rsx! {
                                            h2 { class: "fin-h2", "{item.description}" }
                                            div { {accrual_schedule_detail(item, page)} }
                                            {AccrualDecisionView(port.clone(), item.clone(), page.clone(), done)}
                                            {AccrualPrepareView(port.clone(), item.clone(), page.clone(), done)}
                                            if runs.is_empty() {
                                                p { class: "fin-muted", "No runs yet for this schedule." }
                                            }
                                            for run in runs {
                                                div { key: "{run.id}", class: "fin-void",
                                                    p { class: "fin-void-title", "Accrual run {run.period_start} to {run.period_end}" }
                                                    div { {accrual_run_detail(run)} }
                                                    {AccrualPostView(port.clone(), run.clone(), page.clone(), done)}
                                                }
                                            }
                                        }
                                    },
                                    None => not_found("Accrual schedule not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if error.is_none() && !waiting {
                                {not_found("Accrual schedule not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New accrual schedule",
                    h2 { class: "fin-h2", "New accrual schedule" }
                    {AccrualCreateView(port.clone(), page.clone(), done)}
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedYearPrepare {
    input: YearPrepareDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearPrepareAttempt {
    key: String,
    input: YearPrepareDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearPrepareReceipt {
    prepared: PreparedYearClosing,
    input: YearPrepareDraft,
}

fn held_year_prepare_uncertain(
    held: Option<&PreparedYearPrepare>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_year_prepare_line(held: &PreparedYearPrepare) -> String {
    format!(
        "Result unknown: this fiscal closing ({} to {}) may already have been prepared. Try again resends exactly this closing under the same reference, so it cannot prepare twice. Terms are locked until this resolves — check the closings list, or reload, to see whether it landed before changing anything.",
        held.input.input.start_date, held.input.input.end_date
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedYearDecision {
    input: YearDecisionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearDecisionAttempt {
    key: String,
    input: YearDecisionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct YearDecisionReceipt {
    decided: DecidedYearClosing,
    input: YearDecisionDraft,
}

fn held_year_decision_uncertain(
    held: Option<&PreparedYearDecision>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_year_decision_line(held: &PreparedYearDecision) -> String {
    format!(
        "Result unknown: this fiscal closing decision ({}) may already have applied. Try again resends exactly this decision under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the closings list, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

fn YearPrepareView(
    port: Arc<dyn FinancePort>,
    workspace: YearClosingWorkspace,
    chart_id: String,
    periods: Vec<PeriodRef>,
    done: Callback<()>,
) -> Element {
    if workspace.access.can_write() {
        YearPrepareForm(port, workspace, chart_id, periods, done)
    } else {
        match year_write_note(&workspace.access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn YearPrepareForm(
    port: Arc<dyn FinancePort>,
    workspace: YearClosingWorkspace,
    chart_id: String,
    periods: Vec<PeriodRef>,
    done: Callback<()>,
) -> Element {
    let retained = year_retained_accounts(&workspace)
        .iter()
        .map(|account| (*account).clone())
        .collect::<Vec<YearClosingAccount>>();
    let mut period_in = use_signal(String::new);
    let mut account_in = use_signal(String::new);
    let mut start_in = use_signal(String::new);
    let mut end_in = use_signal(String::new);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedYearPrepare>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<YearPrepareAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<YearPrepareReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.prepare_year_closing(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(prepared_item) => {
                latched_uncertain.set(false);
                receipt.set(Some(YearPrepareReceipt {
                    prepared: prepared_item,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_chart = chart_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_year_closing_workspace(&chart).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let chart_prepare = chart_id.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_year_prepare_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_year_prepare_line(held_item)));
            }
            return;
        }
        match build_year_prepare(
            &workspace_prepare,
            &chart_prepare,
            &period_in.read().clone(),
            &account_in.read().clone(),
            &start_in.read().clone(),
            &end_in.read().clone(),
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| year_closing_prepare_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedYearPrepare { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });

    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(YearPrepareAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let period_now = period_in.read().clone();
    let account_now = account_in.read().clone();
    let start_now = start_in.read().clone();
    let end_now = end_in.read().clone();
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_year_prepare_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Prepare a fiscal closing" }
            p { class: "fin-muted", "Preparing snapshots this chart's profit for the chosen period range as a draft. It requires finance.write — the server re-checks the chart, period, retained earnings account and range. A different reviewer posts it afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This fiscal closing was prepared below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-year-period", "Period" }
                select { id: "fin-year-period", class: "fin-select", value: "{period_now}", disabled: busy || locked,
                    onchange: move |event| { period_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose a period" }
                    for period in periods.clone() {
                        option { key: "period-{period.id}", value: "{period.id}", "{period.start_date} to {period.end_date}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-year-account", "Retained earnings account" }
                select { id: "fin-year-account", class: "fin-select", value: "{account_now}", disabled: busy || locked,
                    onchange: move |event| { account_in.set(event.value()); reset_prepared.call(()); },
                    option { value: "", "Choose an equity account" }
                    for account in retained.clone() {
                        option { key: "retained-{account.id}", value: "{account.id}", "{account.code} · {account.name}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-year-start", "Start date" }
                input { id: "fin-year-start", class: "fin-input", value: "{start_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-year-end", "End date" }
                input { id: "fin-year-end", class: "fin-input", value: "{end_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { end_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-year-reason", "Reason" }
                input { id: "fin-year-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if retained.is_empty() {
                    p { class: "fin-muted", "No active equity account is available on this chart, so no closing can be prepared yet." }
                }
                if periods.is_empty() {
                    p { class: "fin-muted", "No periods are available, so no closing can be prepared yet." }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare closing" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending fiscal closing…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared fiscal closing" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period range" } dd { "{current.input.input.start_date} to {current.input.input.end_date}" } }
                            div { class: "fin-field", dt { "Retained earnings" } dd { "{year_account_label(&workspace, &current.input.input.retained_earnings_account_id)}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.input.reason}" } }
                        }
                        p { class: "fin-muted", "Preparing uses the secure reference held for this closing. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Preparing…" } else { "Prepare fiscal closing" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_year_prepare_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this closing, so none was prepared. Try again resends exactly this closing under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Fiscal closing prepared" }
                    p { class: "fin-balance-ok", role: "status", "{year_prepare_notice(&current_receipt.prepared, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.prepared.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.prepared.version}" } }
                        div { class: "fin-field", dt { "Profit" } dd { "{money(current_receipt.prepared.profit_minor, \"\")}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the closings list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The closing was confirmed, but the closings could not be re-read ({error_line(error)}). Reopen the closings list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_year_prepare(&current_receipt.prepared, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the prepared draft appears in the closings list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the closings list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn YearDecisionView(
    port: Arc<dyn FinancePort>,
    closing: YearClosing,
    workspace: YearClosingWorkspace,
    chart_id: String,
    done: Callback<()>,
) -> Element {
    if can_decide_year(&closing, &workspace, "post")
        || can_decide_year(&closing, &workspace, "reject")
        || can_decide_year(&closing, &workspace, "cancel")
    {
        YearDecisionForm(port, closing, workspace, chart_id, done)
    } else {
        let note = year_decide_note(&closing, &workspace, "post")
            .or_else(|| year_decide_note(&closing, &workspace, "cancel"));
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn YearDecisionForm(
    port: Arc<dyn FinancePort>,
    closing: YearClosing,
    workspace: YearClosingWorkspace,
    chart_id: String,
    done: Callback<()>,
) -> Element {
    let closing_range = format!("{} to {}", closing.start_date, closing.end_date);
    let mut reason_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedYearDecision>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<YearDecisionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<YearDecisionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.decide_year_closing(
                        &a.input.closing_id,
                        &a.input.action,
                        a.input.expected_version,
                        &a.input.reason,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(YearDecisionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_chart = chart_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let chart = receipt_chart.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_year_closing_workspace(&chart).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let closing_prepare = closing.clone();
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_year_decision_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_year_decision_line(held_item)));
            }
            return;
        }
        match build_year_decision(
            &closing_prepare,
            &workspace_prepare,
            &action,
            &reason_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| year_closing_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedYearDecision { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });

    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(YearDecisionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let reason_now = reason_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_year_decision_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let post_ok = can_decide_year(&closing, &workspace, "post");
    let reject_ok = can_decide_year(&closing, &workspace, "reject");
    let cancel_ok = can_decide_year(&closing, &workspace, "cancel");
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this fiscal closing" }
            p { class: "fin-muted", "Posting or rejecting needs finance.approve by a reviewer other than the preparer; cancelling needs finance.write by the preparer, or finance.write plus finance.approve otherwise. The server re-checks this and refuses a closing that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This closing was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-year-decision-reason", "Decision reason" }
                input { id: "fin-year-decision-reason", class: "fin-input", value: "{reason_now}", disabled: busy || locked,
                    oninput: move |event| { reason_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if post_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("post".to_owned()), "Prepare post" }
                        }
                        if reject_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reject".to_owned()), "Prepare reject" }
                        }
                        if cancel_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("cancel".to_owned()), "Prepare cancel" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Closing" } dd { "{closing_range}" } }
                            div { class: "fin-field", dt { "Decision" } dd { "{current.input.action}" } }
                            div { class: "fin-field", dt { "Reason" } dd { "{current.input.reason}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.input.expected_version}" } }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide fiscal closing" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_year_decision_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the closing is unchanged. Try again resends exactly this decision under the same reference; editing the reason discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh closings" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{year_decision_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.decided.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Journal" } dd { "{current_receipt.decided.journal_id.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the closings list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the closings could not be re-read ({error_line(error)}). Reopen the closings list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_year_decision(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the closing record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this closing before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn held_period_create_uncertain(
    held: Option<&PreparedPeriodCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_period_create_line(held: &PreparedPeriodCreate) -> String {
    format!(
        "Result unknown: this period ({} to {}) may already have been created. Try again resends exactly this period under the same reference, so it cannot create twice. Terms are locked until this resolves — check the periods list, or reload, to see whether it landed before changing anything.",
        held.input.input.start_date, held.input.input.end_date
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPeriodCreate {
    input: PeriodCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodCreateAttempt {
    key: String,
    input: PeriodCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodCreateReceipt {
    created: CreatedPeriod,
    input: PeriodCreateDraft,
}

#[allow(non_snake_case)]
fn PeriodCreateView(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    if access.write {
        PeriodCreateForm(port, access, done)
    } else {
        match period_write_note(&access) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn PeriodCreateForm(port: Arc<dyn FinancePort>, access: Access, done: Callback<()>) -> Element {
    let mut name_in = use_signal(String::new);
    let mut start_in = use_signal(String::new);
    let mut end_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPeriodCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PeriodCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PeriodCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_period(&a.input.input, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                receipt.set(Some(PeriodCreateReceipt {
                    created,
                    input: current.input.clone(),
                }));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.list_periods_all().await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let access_prepare = access.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_period_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_period_create_line(held_item)));
            }
            return;
        }
        match build_period_create(
            &access_prepare,
            &name_in.read().clone(),
            &start_in.read().clone(),
            &end_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| period_create_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPeriodCreate { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(PeriodCreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let name_now = name_in.read().clone();
    let start_now = start_in.read().clone();
    let end_now = end_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_period_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Create a period" }
            p { class: "fin-muted", "A new period starts open. Creating needs finance.write — the server re-checks the name and date range and refuses a duplicate range." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This period was created below. It appears in the periods list above." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-period-create-name", "Period name" }
                input { id: "fin-period-create-name", class: "fin-input", value: "{name_now}", disabled: busy || locked,
                    oninput: move |event| { name_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-period-create-start", "Start date" }
                input { id: "fin-period-create-start", class: "fin-input", value: "{start_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { start_in.set(event.value()); reset_prepared.call(()); } }
                label { class: "fin-label", r#for: "fin-period-create-end", "End date" }
                input { id: "fin-period-create-end", class: "fin-input", value: "{end_now}", placeholder: "YYYY-MM-DD", disabled: busy || locked,
                    oninput: move |event| { end_in.set(event.value()); reset_prepared.call(()); } }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call(()), "Prepare period" }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending period…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared period" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Name" } dd { "{current.input.input.name}" } }
                            div { class: "fin-field", dt { "Range" } dd { "{current.input.input.start_date} to {current.input.input.end_date}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this period. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Creating…" } else { "Create period" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh periods" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_period_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this period, so none was created. Try again resends exactly this period under the same reference; editing any field discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh periods" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Period created" }
                    p { class: "fin-balance-ok", role: "status", "{period_create_notice(&current_receipt.created, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Name" } dd { "{current_receipt.created.name}" } }
                        div { class: "fin-field", dt { "Range" } dd { "{current_receipt.created.start_date} to {current_receipt.created.end_date}" } }
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.created.state}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the periods list…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The period was confirmed, but the periods could not be re-read ({error_line(error)}). Reopen the periods list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_period_create(&current_receipt.created, &current_receipt.input, &found.items) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the new open period appears in the periods list with these terms." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the periods list before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn held_period_action_uncertain(
    held: Option<&PreparedPeriodAction>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_period_action_line(held: &PreparedPeriodAction) -> String {
    format!(
        "Result unknown: this period close action ({}) may already have applied. Try again resends exactly this action under the same reference, so it cannot decide twice. Terms are locked until this resolves — check the period, or reload, to see whether it landed before changing anything.",
        held.input.action
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPeriodAction {
    input: PeriodActionDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodActionAttempt {
    key: String,
    input: PeriodActionDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PeriodActionReceipt {
    decided: PeriodCloseResult,
    input: PeriodActionDraft,
}

#[allow(non_snake_case)]
fn PeriodActionView(
    port: Arc<dyn FinancePort>,
    workspace: PeriodCloseWorkspace,
    done: Callback<()>,
) -> Element {
    if can_begin_period_close(&workspace)
        || can_cancel_period_close(&workspace)
        || can_close_period(&workspace)
        || can_reopen_period(&workspace)
    {
        PeriodActionForm(port, workspace, done)
    } else {
        let note = period_begin_note(&workspace)
            .or_else(|| period_cancel_note(&workspace))
            .or_else(|| period_close_note(&workspace))
            .or_else(|| period_reopen_note(&workspace));
        match note {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    }
}

#[allow(non_snake_case)]
fn PeriodActionForm(
    port: Arc<dyn FinancePort>,
    workspace: PeriodCloseWorkspace,
    done: Callback<()>,
) -> Element {
    let period_name = workspace.period.name.clone();
    let period_range = format!(
        "{} to {}",
        workspace.period.start_date, workspace.period.end_date
    );
    let period_id = workspace.period.id.clone();
    let mut text_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPeriodAction>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PeriodActionAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PeriodActionReceipt>);
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let version = a.input.expected_version.unwrap_or(0);
                    let outcome = match a.input.action.as_str() {
                        "begin" => p.begin_period_close(&a.input.period_id, &a.key).await,
                        "cancel" => {
                            p.cancel_period_close(
                                &a.input.period_id,
                                version,
                                &a.input.text,
                                &a.key,
                            )
                            .await
                        }
                        "close" => {
                            p.close_period(&a.input.period_id, &a.input.text, version, &a.key)
                                .await
                        }
                        _ => {
                            p.reopen_period(&a.input.period_id, &a.input.text, version, &a.key)
                                .await
                        }
                    };
                    Some((a.key.clone(), outcome))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*decide_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(decided) => {
                latched_uncertain.set(false);
                receipt.set(Some(PeriodActionReceipt {
                    decided,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let receipt_port = port.clone();
    let receipt_sig = receipt;
    let receipt_period = period_id.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let period = receipt_period.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(_) => Some(p.get_period_close_workspace(&period).await),
                None => None,
            }
        }
    });
    let retry_receipt = Callback::new(move |_: ()| {
        let mut r = receipt_res;
        r.restart();
    });
    let workspace_prepare = workspace.clone();
    let prepare_cb = Callback::new(move |action: String| {
        if attempt.read().is_some() {
            return;
        }
        let held = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_period_action_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_period_action_line(held_item)));
            }
            return;
        }
        match build_period_action(&workspace_prepare, &action, &text_in.read().clone()) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| period_decision_key(&input.action, &nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPeriodAction { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable — reload the page, then try again."
                                .to_owned(),
                        ));
                        prepared.set(None);
                    }
                }
            }
        }
    });
    let submit_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(PeriodActionAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        failed.set(None);
        latched_uncertain.set(false);
        prepared.set(None);
        prep_error.set(None);
        done.call(());
    });
    let reset_prepared = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    let text_now = text_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_period_action_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    let begin_ok = can_begin_period_close(&workspace);
    let cancel_ok = can_cancel_period_close(&workspace);
    let close_ok = can_close_period(&workspace);
    let reopen_ok = can_reopen_period(&workspace);
    let needs_text = cancel_ok || close_ok || reopen_ok;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Decide this period close" }
            p { class: "fin-muted", "Beginning needs finance.write on a clear open period. Cancelling needs finance.write by the preparer, or finance.write plus finance.approve otherwise. Closing and reopening need finance.write plus finance.approve by a different person than the preparer or closer, with review evidence. The server re-checks this and refuses a period that changed since it was loaded." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This period was decided below. Reopen it to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                if needs_text {
                    label { class: "fin-label", r#for: "fin-period-decision-text", "Reason or review evidence" }
                    input { id: "fin-period-decision-text", class: "fin-input", value: "{text_now}", disabled: busy || locked,
                        oninput: move |event| { text_in.set(event.value()); reset_prepared.call(()); } }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        if begin_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("begin".to_owned()), "Prepare begin close" }
                        }
                        if cancel_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("cancel".to_owned()), "Prepare cancel" }
                        }
                        if close_ok {
                            button { class: "fin-btn", disabled: busy || locked, onclick: move |_| prepare_cb.call("close".to_owned()), "Prepare close" }
                        }
                        if reopen_ok {
                            button { class: "fin-btn fin-btn-ghost", disabled: busy || locked, onclick: move |_| prepare_cb.call("reopen".to_owned()), "Prepare reopen" }
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending decision request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared decision" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Period" } dd { "{period_name} ({period_range})" } }
                            div { class: "fin-field", dt { "Action" } dd { "{current.input.action}" } }
                            if !current.input.text.is_empty() {
                                div { class: "fin-field", dt { "Reason or evidence" } dd { "{current.input.text}" } }
                            }
                            if let Some(version) = current.input.expected_version {
                                div { class: "fin-field", dt { "Current close version" } dd { "{version}" } }
                            }
                        }
                        div { class: "fin-void-actions",
                            button { class: "fin-btn", disabled: busy, onclick: move |_| submit_cb.call(()),
                                if busy { "Deciding…" } else { "Decide period close" } }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| refresh_cb.call(()), "Refresh period" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_period_action_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this decision, so the period is unchanged. Try again resends exactly this decision under the same reference; editing the text discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh period" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Decision confirmed" }
                    p { class: "fin-balance-ok", role: "status", "{period_action_notice(&current_receipt.decided, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "State" } dd { "{current_receipt.decided.state}" } }
                        div { class: "fin-field", dt { "Close version" } dd { "{current_receipt.decided.version}" } }
                        div { class: "fin-field", dt { "Reconciliation hash" } dd { "{period_hash_label(&current_receipt.decided.reconciliation_hash)}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the period…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The decision was confirmed, but the period could not be re-read ({error_line(error)}). Reopen the period before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_period_action(&current_receipt.decided, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the period record carries this decision." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen this period before doing anything else with it." }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                    }
                                }
                            },
                        },
                    }
                }
            }
        }
    }
}

fn period_hash_label(hash: &str) -> String {
    if hash.is_empty() {
        "—".to_owned()
    } else {
        hash.to_owned()
    }
}

fn period_close_detail(workspace: &PeriodCloseWorkspace) -> Element {
    let period = &workspace.period;
    let readiness = &workspace.readiness;
    let vat_label = match workspace.vat_ready {
        None => "No statutory VAT profile",
        Some(true) => "Ready",
        Some(false) => "Not ready",
    };
    let recon_label = if workspace.reconciliation_ready {
        "Ready"
    } else {
        "Not ready"
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Name" } dd { "{period.name}" } }
            div { class: "fin-field", dt { "Range" } dd { "{period.start_date} to {period.end_date}" } }
            div { class: "fin-field", dt { "State" } dd { "{period.state}" } }
            div { class: "fin-field", dt { "Close version" } dd { "{period.close_version}" } }
            div { class: "fin-field", dt { "Close started by" } dd { "{period.close_started_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Closed by" } dd { "{period.closed_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Draft journals" } dd { "{readiness.draft_journals}" } }
            div { class: "fin-field", dt { "Draft invoices" } dd { "{readiness.draft_invoices}" } }
            div { class: "fin-field", dt { "Unmatched bank" } dd { "{readiness.unmatched_bank}" } }
            div { class: "fin-field", dt { "Open manufacturing" } dd { "{readiness.open_manufacturing}" } }
            div { class: "fin-field", dt { "Pending calculations" } dd { "{readiness.pending_calculations}" } }
            div { class: "fin-field", dt { "Pending tax" } dd { "{workspace.pending_tax}" } }
            div { class: "fin-field", dt { "Pending source tasks" } dd { "{workspace.pending_source_tasks}" } }
            div { class: "fin-field", dt { "Supplier bills" } dd { "{workspace.supplier_bills}" } }
            div { class: "fin-field", dt { "Supplier bank" } dd { "{workspace.supplier_bank}" } }
            div { class: "fin-field", dt { "Refunds pending" } dd { "{workspace.refunds}" } }
            div { class: "fin-field", dt { "Reconciliations" } dd { "{recon_label}" } }
            div { class: "fin-field", dt { "VAT evidence" } dd { "{vat_label}" } }
            div { class: "fin-field", dt { "Blockers" } dd { "{period_blocker_line(workspace)}" } }
        }
        if !workspace.reconciliations.is_empty() {
            div { class: "fin-rows",
                for item in workspace.reconciliations.clone() {
                    div { key: "recon-{item.account_id}-{item.kind}", class: "fin-row",
                        span {
                            span { class: "fin-row-title", "{item.kind} {item.account_code} · {item.account_name}" }
                            span { class: "fin-row-sub", "{item.chart_name}" }
                        }
                        span { class: "fin-row-amount", "{money(item.difference_minor, &item.currency)}" }
                    }
                }
            }
        }
    }
}

fn year_closing_detail(
    closing: &YearClosing,
    workspace: &YearClosingWorkspace,
    currency: &str,
) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Period range" } dd { "{closing.start_date} to {closing.end_date}" } }
            div { class: "fin-field", dt { "Profit" } dd { "{money(closing.profit_minor, currency)}" } }
            div { class: "fin-field", dt { "Retained earnings" } dd { "{year_account_label(workspace, &closing.retained_earnings_account_id)}" } }
            div { class: "fin-field", dt { "Status" } dd { "{closing.status}" } }
            div { class: "fin-field", dt { "Version" } dd { "{closing.version}" } }
            div { class: "fin-field", dt { "Prepared by" } dd { "{closing.prepared_by}" } }
            div { class: "fin-field", dt { "Reviewed by" } dd { "{closing.reviewed_by.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Journal" } dd { "{closing.journal_id.clone().unwrap_or_else(|| \"—\".to_owned())}" } }
            div { class: "fin-field", dt { "Reason" } dd { "{closing.reason}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn YearClosings(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let refs_port = port.clone();
    let refs_res = use_resource(move || {
        let p = refs_port.clone();
        async move {
            let charts = p.list_charts().await?;
            let periods = p.list_periods().await?;
            Ok::<(Vec<ChartRef>, Vec<PeriodRef>), FinanceError>((charts, periods))
        }
    });
    let mut chart_in = use_signal(String::new);
    let mut picked = use_signal(|| None::<String>);
    let main_port = port.clone();
    let chart_sig = chart_in;
    let workspace_res = use_resource(move || {
        let p = main_port.clone();
        async move {
            let chart = chart_sig.read().clone();
            if chart.trim().is_empty() {
                return Ok::<Option<YearClosingWorkspace>, FinanceError>(None);
            }
            p.get_year_closing_workspace(chart.trim()).await.map(Some)
        }
    });
    let refs_got = refs_res.read();
    let (charts, periods, refs_error) = match view((*refs_got).as_ref()) {
        View::Ready((charts, periods)) => (charts.clone(), periods.clone(), None),
        View::Fail(err) => (Vec::new(), Vec::new(), Some(err.clone())),
        View::Wait => (Vec::new(), Vec::new(), None),
    };
    let refs_waiting = (*refs_got).is_none();
    let chart_now = chart_in.read().clone();
    let currency = charts
        .iter()
        .find(|chart| chart.id == chart_now)
        .map(|chart| chart.base_currency.clone())
        .unwrap_or_default();
    let got = workspace_res.read();
    let (rows, data, error) = match view((*got).as_ref()) {
        View::Ready(Some(page)) => (year_rows(page, &currency), Some(page.clone()), None),
        View::Ready(None) => (Vec::new(), None, None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
        let mut refs = refs_res;
        refs.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut r = workspace_res;
        r.restart();
    });
    let have_chart = !chart_now.trim().is_empty();
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Fiscal year closings", &holding_slug)}
            section { class: "fin-card", aria_label: "Fiscal closings",
                h2 { class: "fin-h2", "Fiscal year closings" }
                if refs_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &refs_error {
                    {fail_block(err, retry)}
                }
                if !refs_waiting && refs_error.is_none() && charts.is_empty() {
                    p { class: "fin-muted", "No charts are available, so no fiscal closing can be shown yet." }
                }
                if !charts.is_empty() {
                    label { class: "fin-label", r#for: "fin-year-chart", "Chart" }
                    select { id: "fin-year-chart", class: "fin-select", value: "{chart_now}",
                        onchange: move |event| { chart_in.set(event.value()); picked.set(None); },
                        option { value: "", "Choose a chart" }
                        for chart in charts.clone() {
                            option { key: "chart-{chart.id}", value: "{chart.id}", "{chart.name} ({chart.base_currency})" }
                        }
                    }
                }
                if have_chart && waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &error {
                    {fail_block(err, retry)}
                }
                if let Some(page) = &data {
                    p { class: "fin-muted", "{year_summary(page)}" }
                }
                if have_chart && !waiting && error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No fiscal closings yet" }
                        p { class: "fin-muted", "Prepared closings for this chart will appear here as soon as one is prepared." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Fiscal closing",
                    match &data {
                        Some(page) => {
                            let found = page.closings.iter().find(|item| &item.id == id);
                            rsx! {
                                match found {
                                    Some(item) => {
                                        rsx! {
                                            h2 { class: "fin-h2", "Fiscal closing {item.start_date} to {item.end_date}" }
                                            div { {year_closing_detail(item, page, &currency)} }
                                            {YearDecisionView(port.clone(), item.clone(), page.clone(), chart_now.clone(), done)}
                                        }
                                    },
                                    None => not_found("Fiscal closing not found"),
                                }
                            }
                        }
                        None => rsx! {
                            if have_chart && error.is_none() && !waiting {
                                {not_found("Fiscal closing not found")}
                            }
                        },
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "fin-card", aria_label: "New fiscal closing",
                    h2 { class: "fin-h2", "New fiscal closing" }
                    {YearPrepareView(port.clone(), page.clone(), chart_now.clone(), periods.clone(), done)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Periods(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let list_port = port.clone();
    let list_res = use_resource(move || {
        let p = list_port.clone();
        async move { p.list_periods_all().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let picked_sig = picked;
    let main_port = port.clone();
    let workspace_res = use_resource(move || {
        let p = main_port.clone();
        async move {
            let id = picked_sig.read().clone();
            match id {
                Some(id) if !id.trim().is_empty() => {
                    Some(p.get_period_close_workspace(id.trim()).await)
                }
                _ => None,
            }
        }
    });
    let list_got = list_res.read();
    let (rows, page, list_error) = match view((*list_got).as_ref()) {
        View::Ready(found) => (period_rows(found), Some(found.clone()), None),
        View::Fail(err) => (Vec::new(), None, Some(err.clone())),
        View::Wait => (Vec::new(), None, None),
    };
    let list_waiting = (*list_got).is_none();
    let got = workspace_res.read();
    let (detail, workspace_error) = match (*got).as_ref() {
        Some(Some(Ok(found))) => (Some(found.clone()), None),
        Some(Some(Err(err))) => (None, Some(err.clone())),
        _ => (None, None),
    };
    let workspace_waiting = picked.read().is_some() && (*got).is_none();
    let want = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = workspace_res;
        work.restart();
    });
    let done = Callback::new(move |_: ()| {
        let mut list = list_res;
        list.restart();
        let mut work = workspace_res;
        work.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Periods", &holding_slug)}
            section { class: "fin-card", aria_label: "Periods",
                h2 { class: "fin-h2", "Periods" }
                if list_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(err) = &list_error {
                    {fail_block(err, retry)}
                }
                if let Some(found) = &page {
                    p { class: "fin-muted", "{period_summary(found)}" }
                }
                if !list_waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No periods yet" }
                        p { class: "fin-muted", "Create the first accounting period below; it starts open." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "fin-card", aria_label: "Period close",
                    if workspace_waiting {
                        p { class: "fin-muted", "Loading…" }
                    }
                    if let Some(err) = &workspace_error {
                        {fail_block(err, retry)}
                    }
                    if let Some(found) = &detail {
                        h2 { class: "fin-h2", "Period {found.period.name}" }
                        div { {period_close_detail(found)} }
                        {PeriodActionView(port.clone(), found.clone(), done)}
                    }
                    if !workspace_waiting && workspace_error.is_none() && detail.is_none() {
                        {not_found("Period not found")}
                    }
                }
            }
            if let Some(found) = &page {
                section { class: "fin-card", aria_label: "New period",
                    h2 { class: "fin-h2", "New period" }
                    {PeriodCreateView(port.clone(), found.access.clone(), done)}
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinanceTab {
    Home,
    Invoices,
    Journals,
    NewJournal,
    Bank,
    Payments,
    Refunds,
    Books,
    DueDrafts,
    BookAdjustments,
    Accruals,
    YearClosings,
    Periods,
}

impl FinanceTab {
    pub const ALL: [FinanceTab; 13] = [
        FinanceTab::Home,
        FinanceTab::Invoices,
        FinanceTab::Journals,
        FinanceTab::NewJournal,
        FinanceTab::Bank,
        FinanceTab::Payments,
        FinanceTab::Refunds,
        FinanceTab::Books,
        FinanceTab::DueDrafts,
        FinanceTab::BookAdjustments,
        FinanceTab::Accruals,
        FinanceTab::YearClosings,
        FinanceTab::Periods,
    ];

    pub fn id(self) -> &'static str {
        match self {
            FinanceTab::Home => "home",
            FinanceTab::Invoices => "invoices",
            FinanceTab::Journals => "journals",
            FinanceTab::NewJournal => "new-journal",
            FinanceTab::Bank => "bank",
            FinanceTab::Payments => "payments",
            FinanceTab::Refunds => "refunds",
            FinanceTab::Books => "books",
            FinanceTab::DueDrafts => "due-drafts",
            FinanceTab::BookAdjustments => "book-adjustments",
            FinanceTab::Accruals => "accruals",
            FinanceTab::YearClosings => "year-closings",
            FinanceTab::Periods => "periods",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FinanceTab::Home => "Home",
            FinanceTab::Invoices => "Invoices",
            FinanceTab::Journals => "Journals",
            FinanceTab::NewJournal => "New journal",
            FinanceTab::Bank => "Bank reconciliation",
            FinanceTab::Payments => "Payments",
            FinanceTab::Refunds => "Refunds",
            FinanceTab::Books => "Books",
            FinanceTab::DueDrafts => "Due drafts",
            FinanceTab::BookAdjustments => "Book adjustments",
            FinanceTab::Accruals => "Accruals",
            FinanceTab::YearClosings => "Fiscal closings",
            FinanceTab::Periods => "Periods",
        }
    }
}

pub fn finance_tab(id: &str) -> Option<FinanceTab> {
    FinanceTab::ALL.iter().copied().find(|tab| tab.id() == id)
}

#[allow(non_snake_case)]
pub fn FinanceApp(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let mut tab = use_signal(|| FinanceTab::Home);
    let current = *tab.read();
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            nav { class: "fin-tabs", aria_label: "Finance sections",
                for item in FinanceTab::ALL {
                    button {
                        key: "{item.id()}",
                        class: if item == current { "fin-tab fin-tab-active" } else { "fin-tab" },
                        aria_pressed: if item == current { "true" } else { "false" },
                        onclick: move |_| tab.set(item),
                        "{item.label()}"
                    }
                }
            }
            match current {
                FinanceTab::Home => rsx! { { FinanceHome(port.clone(), holding_slug.clone()) } },
                FinanceTab::Invoices => rsx! { { InvoiceList(port.clone(), holding_slug.clone()) } },
                FinanceTab::Journals => rsx! { { JournalList(port.clone(), holding_slug.clone()) } },
                FinanceTab::NewJournal => rsx! { { JournalCreate(port.clone(), holding_slug.clone()) } },
                FinanceTab::Bank => rsx! { { BankReconciliation(port.clone(), holding_slug.clone()) } },
                FinanceTab::Payments => rsx! { { PaymentList(port.clone(), holding_slug.clone()) } },
                FinanceTab::Refunds => rsx! { { RefundList(port.clone(), holding_slug.clone()) } },
                FinanceTab::Books => rsx! { { BookMappings(port.clone(), holding_slug.clone()) } },
                FinanceTab::DueDrafts => rsx! { { DueDrafts(port.clone(), holding_slug.clone()) } },
                FinanceTab::BookAdjustments => rsx! { { BookAdjustments(port.clone(), holding_slug.clone()) } },
                FinanceTab::Accruals => rsx! { { Accruals(port.clone(), holding_slug.clone()) } },
                FinanceTab::YearClosings => rsx! { { YearClosings(port.clone(), holding_slug.clone()) } },
                FinanceTab::Periods => rsx! { { Periods(port.clone(), holding_slug.clone()) } },
            }
        }
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use crate::port::{DimensionDefinition, DimensionValue};

    fn line(code: &str, name: &str, debit: i64, credit: i64) -> JournalLine {
        JournalLine {
            account_id: "acct".to_owned(),
            account_code: code.to_owned(),
            account_name: name.to_owned(),
            description: String::new(),
            debit_minor: debit,
            credit_minor: credit,
        }
    }

    fn detail(lines: Vec<JournalLine>) -> JournalDetail {
        let debit_total = lines.iter().map(|item| item.debit_minor).sum();
        let credit_total = lines.iter().map(|item| item.credit_minor).sum();
        JournalDetail {
            journal: Journal {
                id: "j1".to_owned(),
                number: "JV-1".to_owned(),
                memo: String::new(),
                total_minor: debit_total,
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
            },
            lines,
            debit_total,
            credit_total,
            version: None,
            chart_id: None,
            period_id: None,
            entry_date: None,
            source_type: None,
            source_id: None,
            is_opening: None,
            fx_rate_micros: None,
            access: Access::none(),
        }
    }

    fn full_access() -> Access {
        Access {
            read: true,
            write: true,
            approve: true,
            pay: true,
            role: Some("accountant".to_owned()),
        }
    }

    fn viewer_access() -> Access {
        Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        }
    }

    #[test]
    fn labels_fall_back_without_hardcoded_accounts() {
        assert_eq!(
            line_account_label(&line("1000", "Cash", 1, 0), 0),
            "1000 · Cash"
        );
        assert_eq!(line_account_label(&line("", "", 1, 0), 2), "acct");
        let bare = JournalLine {
            account_id: String::new(),
            account_code: String::new(),
            account_name: String::new(),
            description: String::new(),
            debit_minor: 1,
            credit_minor: 0,
        };
        assert_eq!(line_account_label(&bare, 2), "Line 3");
        assert_eq!(line_desc(&bare), "—");
    }

    #[test]
    fn balance_and_review_copy() {
        let shut = detail(vec![
            line("1000", "Cash", 100, 0),
            line("4000", "Sales", 0, 100),
        ]);
        assert!(shut.balanced());
        assert_eq!(balance_line(&shut), "Balanced — debits equal credits.");
        assert_eq!(review_line(1, 2, true), "1 of 2 lines reviewed");
        assert!(review_line(2, 2, true).contains("stay on this device"));
        let open = detail(vec![line("1000", "Cash", 100, 0)]);
        assert_eq!(balance_line(&open), "Out of balance by 1.00 THB");
        assert_eq!(
            review_line(1, 1, false),
            "All lines reviewed, but totals do not balance yet."
        );
        let empty = detail(Vec::new());
        assert!(!empty.balanced());
        assert_eq!(review_line(0, 0, false), "Nothing to review yet.");
    }

    fn inv_detail(state: &str, version: i64, kind: &str, source: &str) -> InvoiceDetail {
        InvoiceDetail {
            invoice: Invoice {
                id: "inv1".to_owned(),
                number: "INV-1".to_owned(),
                counterparty: "Acme".to_owned(),
                total_minor: 500,
                currency: "THB".to_owned(),
                state: state.to_owned(),
            },
            version,
            kind: kind.to_owned(),
            source_type: source.to_owned(),
            access: full_access(),
        }
    }

    #[test]
    fn viewer_cannot_write_or_approve() {
        let mut invoice = inv_detail("draft", 3, "receivable", "standalone");
        invoice.access = viewer_access();
        assert!(!can_void(&invoice));
        assert!(
            void_note(&invoice)
                .expect("permission note")
                .contains("finance.write")
        );
        let mut writer_invoice = inv_detail("draft", 3, "receivable", "standalone");
        writer_invoice.access.approve = false;
        assert!(can_void(&writer_invoice));

        let mut draft = full_detail("draft", "manual", None, false, 2, balanced_lines());
        draft.access = viewer_access();
        assert!(!can_correct(&draft));
        assert!(
            correct_note(&draft)
                .expect("permission note")
                .contains("finance.write")
        );
        assert!(!can_post(&draft));
        assert_eq!(
            build_post(&draft).expect_err("viewer cannot post"),
            "Your role can view this journal but cannot post it. Posting needs the finance.write and finance.approve permissions."
        );

        let mut write_only = full_detail("draft", "manual", None, false, 2, balanced_lines());
        write_only.access.approve = false;
        assert!(can_correct(&write_only));
        assert!(!can_post(&write_only));
        assert!(
            post_note(&write_only)
                .expect("permission note")
                .contains("finance.approve")
        );

        let mut posted = full_detail("posted", "manual", None, false, 2, balanced_lines());
        posted.access = viewer_access();
        assert!(!can_reverse(&posted));
        assert!(
            reverse_note(&posted)
                .expect("permission note")
                .contains("finance.write")
        );
        let periods = vec![PeriodRef {
            id: "period-1".to_owned(),
            name: "Jan".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: "open".to_owned(),
        }];
        assert!(build_reverse(&posted, &periods, "period-1", "2026-01-20", "").is_err());

        assert!(create_perm_note(&viewer_access()).is_some());
        assert!(create_perm_note(&Access::none()).is_some());
        assert_eq!(create_perm_note(&full_access()), None);

        let txn = bank_txn("unmatched", 2, -5000);
        assert!(!can_reconcile(&viewer_access(), &txn));
        assert!(can_reconcile(&full_access(), &txn));
        assert!(reconcile_perm_note(&viewer_access()).is_some());
        assert_eq!(reconcile_perm_note(&full_access()), None);
    }

    #[test]
    fn page_merge_dedupes_by_id() {
        let inv = |id: &str| Invoice {
            id: id.to_owned(),
            number: id.to_owned(),
            counterparty: String::new(),
            total_minor: 0,
            currency: "THB".to_owned(),
            state: "draft".to_owned(),
        };
        let merged = merge_invoices(
            &[inv("a"), inv("b")],
            &[inv("c")],
            &[inv("b"), inv("d"), inv("d")],
        );
        assert_eq!(
            merged
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["c", "d"]
        );
        let jou = |id: &str| Journal {
            id: id.to_owned(),
            number: id.to_owned(),
            memo: String::new(),
            total_minor: 0,
            currency: "THB".to_owned(),
            state: "draft".to_owned(),
        };
        let merged = merge_journals(&[jou("a")], &[], &[jou("a"), jou("b")]);
        assert_eq!(
            merged
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec!["b"]
        );
    }

    #[test]
    fn void_eligibility_mirrors_server_predicate() {
        let open = inv_detail("draft", 3, "receivable", "standalone");
        assert!(can_void(&open));
        assert_eq!(void_note(&open), None);
        assert!(!can_void(&inv_detail(
            "posted",
            3,
            "receivable",
            "standalone"
        )));
        assert!(!can_void(&inv_detail(
            "draft",
            0,
            "receivable",
            "standalone"
        )));
        assert!(!can_void(&inv_detail(
            "draft",
            9_007_199_254_740_991,
            "receivable",
            "standalone"
        )));
        assert!(!can_void(&inv_detail("draft", 3, "payable", "standalone")));
        assert!(!can_void(&inv_detail(
            "draft",
            3,
            "receivable",
            "opening_import"
        )));
        assert_eq!(
            void_note(&inv_detail("draft", 3, "payable", "standalone")),
            Some("Only standalone draft sales invoices can be voided here.".to_owned())
        );
        assert_eq!(
            void_note(&inv_detail("voided", 4, "receivable", "standalone")),
            Some("This invoice was voided.".to_owned())
        );
        assert_eq!(
            void_note(&inv_detail("paid", 4, "receivable", "standalone")),
            None
        );
    }

    #[test]
    fn tabs_have_unique_ids_and_round_trip() {
        let mut ids: Vec<&str> = FinanceTab::ALL.iter().map(|tab| tab.id()).collect();
        for tab in FinanceTab::ALL {
            assert_eq!(finance_tab(tab.id()), Some(tab));
            assert!(!tab.label().trim().is_empty());
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FinanceTab::ALL.len());
        assert_eq!(finance_tab(""), None);
        assert_eq!(finance_tab("Home"), None);
        assert_eq!(finance_tab("invoices "), None);
        assert_eq!(finance_tab("payment"), None);
    }

    #[test]
    fn void_notice_reports_server_status() {
        let voided = crate::port::Voided {
            id: "inv1".to_owned(),
            status: "voided".to_owned(),
            version: 4,
        };
        assert_eq!(
            void_notice(&voided),
            "Voided — server confirms voided (version 4)."
        );
    }

    fn dimension_form(code: &str, name: &str) -> DimensionValueForm {
        DimensionValueForm {
            code: code.to_owned(),
            name: name.to_owned(),
        }
    }

    fn dimension_workspace() -> BookWorkspace {
        BookWorkspace {
            rules: Vec::new(),
            mappings: Vec::new(),
            definitions: vec![DimensionDefinition {
                id: "dim-1".to_owned(),
                code: "branch".to_owned(),
                name: "Branch".to_owned(),
                required: false,
                status: "active".to_owned(),
                version: 1,
            }],
            values: vec![
                DimensionValue {
                    id: "val-1".to_owned(),
                    dimension_id: "dim-1".to_owned(),
                    code: "A".to_owned(),
                    name: "Alpha".to_owned(),
                    status: "active".to_owned(),
                    version: 1,
                },
                DimensionValue {
                    id: "val-2".to_owned(),
                    dimension_id: "dim-1".to_owned(),
                    code: "B".to_owned(),
                    name: "Beta".to_owned(),
                    status: "active".to_owned(),
                    version: 1,
                },
            ],
            charts: Vec::new(),
            accounts: Vec::new(),
            periods: Vec::new(),
            access: full_access(),
        }
    }

    #[test]
    fn dimension_build_trims_and_gates_by_write() {
        let values = vec![
            dimension_form(" A ", " Alpha "),
            dimension_form("B", "Beta"),
        ];
        let input =
            build_dimension(&full_access(), "branch", " Branch ", false, &values).expect("build");
        assert_eq!(input.name, "Branch");
        assert_eq!(input.values[0].code, "A");
        assert_eq!(input.values[0].name, "Alpha");
        assert!(can_create_dimension(&full_access()));
        assert_eq!(dimension_write_note(&full_access()), None);

        assert!(!can_create_dimension(&viewer_access()));
        assert!(
            dimension_write_note(&viewer_access())
                .expect("permission note")
                .contains("finance.write")
        );
        let denied = build_dimension(&viewer_access(), "branch", "Branch", false, &values)
            .expect_err("viewer cannot create");
        assert!(denied.contains("finance.write"), "{denied}");

        let duplicate = vec![dimension_form("A", "Alpha"), dimension_form(" A ", "Again")];
        let err = build_dimension(&full_access(), "branch", "Branch", false, &duplicate)
            .expect_err("duplicate codes");
        assert!(err.contains("unique"), "{err}");
        let err = build_dimension(&full_access(), "Branch", "Branch", false, &values)
            .expect_err("bad code");
        assert!(err.contains("dimension code"), "{err}");
        let err =
            build_dimension(&full_access(), "branch", "Branch", false, &[]).expect_err("no values");
        assert!(err.contains("at least one"), "{err}");
    }

    #[test]
    fn dimension_rows_join_values() {
        let rows = dimension_rows(&dimension_workspace());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "dim-1");
        assert_eq!(rows[0].title, "Branch");
        assert_eq!(rows[0].sub, "branch · optional · active");
        assert_eq!(rows[0].amount, "2 values");
    }

    #[test]
    fn dimension_confirm_round_trips_and_rejects_mismatch() {
        let values = vec![dimension_form("A", "Alpha"), dimension_form("B", "Beta")];
        let input =
            build_dimension(&full_access(), "branch", "Branch", false, &values).expect("build");
        let created = CreatedDimension {
            id: "dim-1".to_owned(),
            status: "active".to_owned(),
            version: 1,
        };
        assert_eq!(
            dimension_create_notice(&created, &input),
            "Dimension Branch (branch) created — server confirms status active (version 1), 2 values."
        );
        assert!(confirm_dimension_create(&created, &input, &dimension_workspace()).is_ok());
        let mut changed = dimension_workspace();
        changed.values[0].name = "Changed".to_owned();
        assert!(confirm_dimension_create(&created, &input, &changed).is_err());
        let missing = BookWorkspace {
            definitions: Vec::new(),
            values: Vec::new(),
            ..dimension_workspace()
        };
        assert!(confirm_dimension_create(&created, &input, &missing).is_err());
        let mut wrong_version = dimension_workspace();
        wrong_version.definitions[0].version = 2;
        assert!(confirm_dimension_create(&created, &input, &wrong_version).is_err());
    }

    fn form_line(account: &str, debit: &str, credit: &str) -> LineForm {
        LineForm {
            account_id: account.to_owned(),
            description: String::new(),
            debit: debit.to_owned(),
            credit: credit.to_owned(),
        }
    }

    #[test]
    fn build_draft_parses_exact_minor() {
        let lines = vec![
            form_line("acct-cash", "100.00", ""),
            form_line("acct-sales", "", "100"),
        ];
        let input = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "thb",
            "",
            "Memo",
            "THB",
            &lines,
        )
        .expect("draft");
        assert_eq!(input.currency, "THB");
        assert_eq!(input.lines[0].debit_minor, 10_000);
        assert_eq!(input.lines[1].credit_minor, 10_000);
        assert_eq!(form_totals(&lines), Some((10_000, 10_000)));
    }

    #[test]
    fn build_draft_fails_closed() {
        let lines = vec![
            form_line("acct-cash", "10.005", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "THB",
            "",
            "",
            "THB",
            &lines,
        )
        .expect_err("scale");
        assert!(err.contains("two decimal places"), "{err}");
        let both = vec![
            form_line("acct-cash", "10.00", "10.00"),
            form_line("acct-sales", "", "10.00"),
        ];
        assert!(
            build_journal_draft(
                "chart-1",
                "period-1",
                "2026-01-15",
                "THB",
                "",
                "",
                "THB",
                &both
            )
            .is_err()
        );
        let open = vec![
            form_line("acct-cash", "10.00", ""),
            form_line("acct-sales", "", "9.99"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "THB",
            "",
            "",
            "THB",
            &open,
        )
        .expect_err("balance");
        assert_eq!(err, "Debits and credits must balance.");
        let no_account = vec![
            form_line("", "10.00", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        assert!(
            build_journal_draft(
                "chart-1",
                "period-1",
                "2026-01-15",
                "THB",
                "",
                "",
                "THB",
                &no_account
            )
            .is_err()
        );
    }

    #[test]
    fn build_draft_requires_fx_for_foreign_currency() {
        let lines = vec![
            form_line("acct-cash", "10.00", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "USD",
            "",
            "",
            "THB",
            &lines,
        )
        .expect_err("fx required");
        assert!(err.contains("exchange rate"), "{err}");
        let input = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "USD",
            "31.25",
            "",
            "THB",
            &lines,
        )
        .expect("draft");
        assert_eq!(input.fx_rate.as_deref(), Some("31.25"));
    }

    #[test]
    fn forbidden_shows_server_denial_not_sign_in() {
        let denied = FinanceError::Forbidden(
            "A different finance approver must post a manual journal.".to_owned(),
        );
        assert_eq!(
            error_line(&denied),
            "A different finance approver must post a manual journal."
        );
        assert!(!retryable(&denied));
        assert!(error_line(&FinanceError::Unauthorized).contains("Sign-in required"));
        assert!(retryable(&FinanceError::Unauthorized));
        assert_eq!(
            error_line(&FinanceError::Forbidden(String::new())),
            "Permission denied."
        );
        assert!(!held_post_uncertain(
            "key-1",
            Some(&("key-1".to_owned(), denied))
        ));
        let conflict = FinanceError::Conflict("The record changed. Refresh it.".to_owned());
        assert!(error_line(&conflict).contains("Refresh the record"));
        assert!(!retryable(&conflict));
        assert!(!held_post_uncertain(
            "key-1",
            Some(&("key-1".to_owned(), conflict))
        ));
    }

    #[test]
    fn uncertain_held_preserves_exact_amount() {
        let held = Prepared {
            input: JournalDraftInput {
                chart_id: "chart-1".to_owned(),
                period_id: "period-1".to_owned(),
                entry_date: "2026-01-15".to_owned(),
                currency: "THB".to_owned(),
                fx_rate: None,
                memo: String::new(),
                lines: vec![
                    JournalLineDraft {
                        account_id: "acct-cash".to_owned(),
                        description: String::new(),
                        debit_minor: 10_001,
                        credit_minor: 0,
                    },
                    JournalLineDraft {
                        account_id: "acct-sales".to_owned(),
                        description: String::new(),
                        debit_minor: 0,
                        credit_minor: 10_001,
                    },
                ],
            },
            key: "finance-journal-create-test".to_owned(),
        };
        let lost = FinanceError::Unavailable("response lost".to_owned());
        assert!(held_uncertain(
            Some(&held),
            Some(&("finance-journal-create-test".to_owned(), lost.clone()))
        ));
        assert!(!held_uncertain(
            Some(&held),
            Some(&("other-key".to_owned(), lost.clone()))
        ));
        assert!(!held_uncertain(
            Some(&held),
            Some(&(
                "finance-journal-create-test".to_owned(),
                FinanceError::Invalid("rejected".to_owned())
            ))
        ));
        assert!(!held_uncertain(
            None,
            Some(&("finance-journal-create-test".to_owned(), lost))
        ));
        let line = uncertain_line(&held);
        assert!(line.contains("100.01 THB"), "{line}");
        assert!(line.contains("cannot create a duplicate"), "{line}");
    }

    fn full_detail(
        state: &str,
        source_type: &str,
        source_id: Option<&str>,
        is_opening: bool,
        version: i64,
        lines: Vec<JournalLine>,
    ) -> JournalDetail {
        let debit_total = lines.iter().map(|item| item.debit_minor).sum();
        let credit_total = lines.iter().map(|item| item.credit_minor).sum();
        JournalDetail {
            journal: Journal {
                id: "j1".to_owned(),
                number: "JV-1".to_owned(),
                memo: "Memo".to_owned(),
                total_minor: debit_total,
                currency: "THB".to_owned(),
                state: state.to_owned(),
            },
            lines,
            debit_total,
            credit_total,
            version: Some(version),
            chart_id: Some("chart-1".to_owned()),
            period_id: Some("period-1".to_owned()),
            entry_date: Some("2026-01-15".to_owned()),
            source_type: Some(source_type.to_owned()),
            source_id: source_id.map(str::to_owned),
            is_opening: Some(is_opening),
            fx_rate_micros: Some(1_000_000),
            access: full_access(),
        }
    }

    fn balanced_lines() -> Vec<JournalLine> {
        vec![
            line("1000", "Cash", 10_000, 0),
            line("4000", "Sales", 0, 10_000),
        ]
    }

    fn submitted_input() -> JournalDraftInput {
        JournalDraftInput {
            chart_id: "chart-1".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-01-15".to_owned(),
            currency: "THB".to_owned(),
            fx_rate: None,
            memo: "Memo".to_owned(),
            lines: vec![
                JournalLineDraft {
                    account_id: "acct".to_owned(),
                    description: String::new(),
                    debit_minor: 10_000,
                    credit_minor: 0,
                },
                JournalLineDraft {
                    account_id: "acct".to_owned(),
                    description: String::new(),
                    debit_minor: 0,
                    credit_minor: 10_000,
                },
            ],
        }
    }

    #[test]
    fn correction_gate_mirrors_server_predicate() {
        let open = full_detail("draft", "manual", None, false, 3, balanced_lines());
        assert!(can_correct(&open));
        assert_eq!(correct_note(&open), None);
        assert!(!can_correct(&full_detail(
            "posted",
            "manual",
            None,
            false,
            3,
            balanced_lines()
        )));
        assert!(!can_correct(&full_detail(
            "draft",
            "invoice",
            None,
            false,
            3,
            balanced_lines()
        )));
        assert!(!can_correct(&full_detail(
            "draft",
            "manual",
            Some("src-1"),
            false,
            3,
            balanced_lines()
        )));
        assert!(!can_correct(&full_detail(
            "draft",
            "manual",
            None,
            true,
            3,
            balanced_lines()
        )));
        assert_eq!(
            correct_note(&full_detail(
                "posted",
                "manual",
                None,
                false,
                3,
                balanced_lines()
            )),
            Some("Only draft manual journals can be corrected here.".to_owned())
        );
    }

    #[test]
    fn confirm_create_requires_exact_re_read() {
        let created = CreatedJournal {
            id: "j1".to_owned(),
            number: "JV-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            debit_minor: 10_000,
            credit_minor: 10_000,
            base_currency: "THB".to_owned(),
        };
        let found = full_detail("draft", "manual", None, false, 1, balanced_lines());
        assert!(confirm_create(&created, &submitted_input(), &found).is_ok());
        let mut short = found.clone();
        short.debit_total -= 1;
        let err = confirm_create(&created, &submitted_input(), &short).expect_err("totals");
        assert!(err.contains("totals"), "{err}");
        let mut wrong_ccy = found.clone();
        wrong_ccy.journal.currency = "USD".to_owned();
        assert!(confirm_create(&created, &submitted_input(), &wrong_ccy).is_err());
        let mut missing_line = found.clone();
        missing_line.lines.pop();
        assert!(confirm_create(&created, &submitted_input(), &missing_line).is_err());
    }

    #[test]
    fn confirm_correction_requires_exact_re_read() {
        let edited = EditedJournal {
            id: "j1".to_owned(),
            status: "draft".to_owned(),
            version: 4,
        };
        let found = full_detail("draft", "manual", None, false, 4, balanced_lines());
        assert!(confirm_correction(&edited, &submitted_input(), &found).is_ok());
        let mut moved = found.clone();
        moved.chart_id = Some("chart-2".to_owned());
        let err = confirm_correction(&edited, &submitted_input(), &moved).expect_err("chart");
        assert!(err.contains("chart"), "{err}");
        let mut posted = found.clone();
        posted.journal.state = "posted".to_owned();
        assert!(confirm_correction(&edited, &submitted_input(), &posted).is_err());
        let line_text = correction_receipt_line(&edited, "JV-1", &submitted_input());
        assert_eq!(
            line_text,
            "Journal JV-1 corrected — server confirms status draft (version 4), total 100.00 THB."
        );
    }

    #[test]
    fn uncertain_edit_preserves_exact_amount() {
        let held = PreparedEdit {
            input: submitted_input(),
            reason: "Correct a typo in the memo".to_owned(),
            key: "finance-journal-edit-test".to_owned(),
        };
        let lost = FinanceError::Unavailable("response lost".to_owned());
        assert!(held_edit_uncertain(
            Some(&held),
            Some(&("finance-journal-edit-test".to_owned(), lost.clone()))
        ));
        assert!(!held_edit_uncertain(
            Some(&held),
            Some(&("other-key".to_owned(), lost.clone()))
        ));
        assert!(!held_edit_uncertain(
            Some(&held),
            Some(&(
                "finance-journal-edit-test".to_owned(),
                FinanceError::Invalid("rejected".to_owned())
            ))
        ));
        let line = uncertain_edit_line(&held);
        assert!(line.contains("100.00 THB"), "{line}");
        assert!(line.contains("cannot apply twice"), "{line}");
    }

    #[test]
    fn created_notice_reports_server_confirmation() {
        let created = CreatedJournal {
            id: "journal-1".to_owned(),
            number: "J-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            debit_minor: 10_000,
            credit_minor: 10_000,
            base_currency: "THB".to_owned(),
        };
        assert_eq!(
            created_notice(&created, "THB"),
            "Journal J-1 created — server confirms status draft (version 1), total 100.00 THB · book currency THB."
        );
        assert_eq!(
            created_notice(&created, "USD"),
            "Journal J-1 created — server confirms status draft (version 1), total 100.00 USD · book currency THB."
        );
    }

    fn bank_txn(status: &str, version: i64, amount: i64) -> BankTransaction {
        BankTransaction {
            id: "bt1".to_owned(),
            external_id: "EXT-9".to_owned(),
            description: "Refund".to_owned(),
            transaction_date: "2026-01-15".to_owned(),
            amount_minor: amount,
            currency: "THB".to_owned(),
            match_status: status.to_owned(),
            matched_type: None,
            matched_id: None,
            version,
            bank_account: "bank-1".to_owned(),
            statement_number: "S-1".to_owned(),
        }
    }

    fn candidate(
        kind: &str,
        status: &str,
        amount: i64,
        withheld: i64,
        currency: &str,
        bank_account: Option<&str>,
    ) -> PaymentCandidate {
        PaymentCandidate {
            id: "pay1".to_owned(),
            number: "P-1".to_owned(),
            kind: kind.to_owned(),
            status: status.to_owned(),
            payment_date: "2026-01-14".to_owned(),
            amount_minor: amount,
            withheld_minor: withheld,
            currency: currency.to_owned(),
            bank_account: bank_account.map(str::to_owned),
        }
    }

    #[test]
    fn reconcile_gate_mirrors_server_predicate() {
        assert!(can_reconcile_txn(&bank_txn("unmatched", 2, -5000)));
        assert!(can_reconcile_txn(&bank_txn("proposed", 1, -5000)));
        assert!(!can_reconcile_txn(&bank_txn("matched", 2, -5000)));
        assert!(!can_reconcile_txn(&bank_txn("ignored", 2, -5000)));
        assert!(!can_reconcile_txn(&bank_txn("unmatched", 0, -5000)));
        let matched = bank_txn("matched", 2, -5000);
        assert_eq!(
            txn_note(&matched).as_deref(),
            Some("This bank row is already matched.")
        );
    }

    #[test]
    fn candidate_block_uses_signed_amount_rules() {
        let txn = bank_txn("unmatched", 2, -5000);
        let payment = candidate("payment", "released", 6000, 1000, "THB", Some("bank-1"));
        assert_eq!(candidate_signed_minor(&payment), Some(-5000));
        assert_eq!(candidate_block(&txn, &payment), None);
        let receipt = candidate("receipt", "settled", 5000, 0, "THB", Some("bank-1"));
        assert_eq!(candidate_signed_minor(&receipt), Some(5000));
        assert_eq!(
            candidate_block(&txn, &receipt).as_deref(),
            Some("Payment amount does not match this bank row.")
        );
        let draft = candidate("payment", "draft", 6000, 1000, "THB", Some("bank-1"));
        assert_eq!(
            candidate_block(&txn, &draft).as_deref(),
            Some("Payment is not released or settled.")
        );
        let foreign = candidate("payment", "released", 6000, 1000, "USD", Some("bank-1"));
        assert_eq!(
            candidate_block(&txn, &foreign).as_deref(),
            Some("Payment currency differs from this bank row.")
        );
        let other_bank = candidate("payment", "released", 6000, 1000, "THB", Some("bank-2"));
        assert_eq!(
            candidate_block(&txn, &other_bank).as_deref(),
            Some("Payment uses a different bank account.")
        );
        let no_bank = candidate("payment", "released", 6000, 1000, "THB", None);
        assert_eq!(
            candidate_block(&txn, &no_bank).as_deref(),
            Some("Payment uses a different bank account.")
        );
    }

    #[test]
    fn build_reconcile_requires_exact_candidate_and_proof() {
        let txn = bank_txn("unmatched", 2, -5000);
        let payment = candidate("payment", "released", 6000, 1000, "THB", Some("bank-1"));
        let draft = build_reconcile(
            &full_access(),
            &txn,
            &[payment.clone()],
            "pay1",
            " Statement S-1 checked ",
        )
        .expect("draft");
        assert_eq!(draft.transaction_id, "bt1");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.matched_id, "pay1");
        assert_eq!(draft.proof, "Statement S-1 checked");
        assert!(build_reconcile(&full_access(), &txn, &[payment.clone()], "pay1", "  ").is_err());
        assert!(
            build_reconcile(
                &full_access(),
                &txn,
                &[payment.clone()],
                "other",
                "evidence"
            )
            .is_err()
        );
        assert!(build_reconcile(&full_access(), &txn, &[payment.clone()], "", "evidence").is_err());
        let matched = bank_txn("matched", 2, -5000);
        assert!(build_reconcile(&full_access(), &matched, &[payment], "pay1", "evidence").is_err());
        assert_eq!(
            build_reconcile(
                &viewer_access(),
                &txn,
                &[candidate(
                    "payment",
                    "released",
                    6000,
                    1000,
                    "THB",
                    Some("bank-1")
                )],
                "pay1",
                "evidence"
            )
            .expect_err("viewer cannot reconcile"),
            "Your role can view bank rows but cannot match them. Matching needs the finance.approve permission."
        );
    }

    #[test]
    fn confirm_reconcile_requires_exact_re_read() {
        let draft = ReconcileDraft {
            transaction_id: "bt1".to_owned(),
            expected_version: 2,
            matched_id: "pay1".to_owned(),
            proof: "Statement S-1 checked".to_owned(),
        };
        let reconciled = Reconciled {
            id: "bt1".to_owned(),
            status: "matched".to_owned(),
            version: 3,
            matched_type: "payment".to_owned(),
            matched_id: "pay1".to_owned(),
        };
        let mut found = bank_txn("matched", 3, -5000);
        found.matched_type = Some("payment".to_owned());
        found.matched_id = Some("pay1".to_owned());
        assert!(confirm_reconcile(&reconciled, &draft, &found).is_ok());
        let mut open = found.clone();
        open.match_status = "unmatched".to_owned();
        assert!(confirm_reconcile(&reconciled, &draft, &open).is_err());
        let mut stale = found.clone();
        stale.version = 2;
        assert!(confirm_reconcile(&reconciled, &draft, &stale).is_err());
        let mut wrong_payment = found;
        wrong_payment.matched_id = Some("pay2".to_owned());
        let err = confirm_reconcile(&reconciled, &draft, &wrong_payment).expect_err("payment");
        assert!(err.contains("payment"), "{err}");
        let notice = reconcile_notice(&reconciled);
        assert!(notice.contains("matched"), "{notice}");
        assert!(notice.contains("pay1"), "{notice}");
    }

    #[test]
    fn bank_row_renders_signed_amount() {
        let row = bank_row(&bank_txn("unmatched", 2, -5000));
        assert_eq!(row.title, "EXT-9");
        assert_eq!(row.amount, "-50.00 THB");
        assert!(row.sub.contains("2026-01-15"), "{}", row.sub);
        assert!(row.sub.contains("unmatched"), "{}", row.sub);
    }

    fn open_periods() -> Vec<PeriodRef> {
        vec![
            PeriodRef {
                id: "period-1".to_owned(),
                name: "January".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
            },
            PeriodRef {
                id: "period-2".to_owned(),
                name: "February".to_owned(),
                start_date: "2026-02-01".to_owned(),
                end_date: "2026-02-28".to_owned(),
                state: "open".to_owned(),
            },
        ]
    }

    #[test]
    fn reversal_gate_mirrors_server_predicate() {
        let open = full_detail("posted", "manual", None, false, 3, balanced_lines());
        assert!(can_reverse(&open));
        assert_eq!(reverse_note(&open), None);
        assert!(can_reverse(&full_detail(
            "posted",
            "opening_import",
            None,
            true,
            3,
            balanced_lines()
        )));
        assert!(can_reverse(&full_detail(
            "posted",
            "reversal",
            Some("j0"),
            false,
            3,
            balanced_lines()
        )));
        let draft = full_detail("draft", "manual", None, false, 3, balanced_lines());
        assert!(!can_reverse(&draft));
        assert_eq!(
            reverse_note(&draft).as_deref(),
            Some("Only posted journals can be reversed here.")
        );
        let reversed = full_detail("reversed", "manual", None, false, 4, balanced_lines());
        assert!(!can_reverse(&reversed));
        assert_eq!(
            reverse_note(&reversed).as_deref(),
            Some("This journal was already reversed.")
        );
        assert!(!can_reverse(&full_detail(
            "posted",
            "invoice",
            Some("inv-1"),
            false,
            3,
            balanced_lines()
        )));
        assert!(!can_reverse(&full_detail(
            "posted",
            "manual",
            None,
            false,
            3,
            vec![
                line("1000", "Cash", 10_000, 0),
                line("4000", "Sales", 0, 9_000),
            ]
        )));
        assert!(!can_reverse(&full_detail(
            "posted",
            "manual",
            None,
            false,
            0,
            balanced_lines()
        )));
    }

    #[test]
    fn build_reverse_requires_open_period_containing_date() {
        let detail = full_detail("posted", "manual", None, false, 3, balanced_lines());
        let periods = open_periods();
        let draft = build_reverse(
            &detail,
            &periods,
            " period-1 ",
            "2026-01-15",
            " Correction ",
        )
        .expect("draft");
        assert_eq!(draft.journal_id, "j1");
        assert_eq!(draft.expected_version, 3);
        assert_eq!(draft.period_id, "period-1");
        assert_eq!(draft.entry_date, "2026-01-15");
        assert_eq!(draft.memo.as_deref(), Some("Correction"));
        assert_eq!(draft.debit_minor, 10_000);
        assert_eq!(draft.original_lines.len(), 2);
        let bare = build_reverse(&detail, &periods, "period-2", "2026-02-01", "  ").expect("draft");
        assert_eq!(bare.memo, None);
        assert_eq!(bare.period_id, "period-2");
        let outside =
            build_reverse(&detail, &periods, "period-2", "2026-01-20", "").expect_err("outside");
        assert!(outside.contains("inside the selected period"), "{outside}");
        let closed =
            build_reverse(&detail, &periods, "period-9", "2026-01-20", "").expect_err("closed");
        assert!(closed.contains("not open"), "{closed}");
        let early =
            build_reverse(&detail, &periods, "period-1", "2026-01-14", "").expect_err("early");
        assert!(early.contains("cannot be before"), "{early}");
        assert!(build_reverse(&detail, &periods, "period-1", "2026-02-30", "").is_err());
        assert!(build_reverse(&detail, &periods, " ", "2026-01-15", "").is_err());
        let draft_detail = full_detail("draft", "manual", None, false, 3, balanced_lines());
        assert!(build_reverse(&draft_detail, &periods, "period-1", "2026-01-15", "").is_err());
    }

    #[test]
    fn period_date_block_only_blocks_dates_outside_the_period() {
        let periods = open_periods();
        assert_eq!(period_date_block(&periods, "period-1", "2026-01-01"), None);
        assert_eq!(
            period_date_block(&periods, " period-1 ", "2026-01-31"),
            None
        );
        assert_eq!(period_date_block(&periods, "period-2", "2026-02-28"), None);
        let before = period_date_block(&periods, "period-1", "2025-12-31")
            .expect("before period must block");
        assert!(before.contains("inside the selected period"), "{before}");
        let after =
            period_date_block(&periods, "period-1", "2026-02-01").expect("after period must block");
        assert!(after.contains("2026-01-01 to 2026-01-31"), "{after}");
        assert_eq!(period_date_block(&periods, "period-9", "2026-01-15"), None);
        assert_eq!(period_date_block(&periods, "", "2026-01-15"), None);
    }

    #[test]
    fn confirm_reverse_requires_exact_re_read() {
        let detail = full_detail("posted", "manual", None, false, 3, balanced_lines());
        let draft =
            build_reverse(&detail, &open_periods(), "period-1", "2026-01-15", "").expect("draft");
        let reversed = ReversedJournal {
            reversal_journal_id: "reversal-k1".to_owned(),
            reversed_journal_id: "j1".to_owned(),
        };
        let mut original_found =
            full_detail("reversed", "manual", None, false, 4, balanced_lines());
        let mut reversal_found = full_detail(
            "posted",
            "reversal",
            Some("j1"),
            false,
            1,
            vec![
                line("1000", "Cash", 0, 10_000),
                line("4000", "Sales", 10_000, 0),
            ],
        );
        reversal_found.journal.id = "reversal-k1".to_owned();
        assert!(confirm_reverse(&reversed, &draft, &original_found, &reversal_found).is_ok());
        let mut still_posted = original_found.clone();
        still_posted.journal.state = "posted".to_owned();
        let err =
            confirm_reverse(&reversed, &draft, &still_posted, &reversal_found).expect_err("posted");
        assert!(err.contains("not reversed"), "{err}");
        let mut stale = original_found.clone();
        stale.version = Some(3);
        let err = confirm_reverse(&reversed, &draft, &stale, &reversal_found).expect_err("version");
        assert!(err.contains("version differs"), "{err}");
        let mut same_direction = reversal_found.clone();
        same_direction.lines = balanced_lines();
        let err = confirm_reverse(&reversed, &draft, &original_found, &same_direction)
            .expect_err("inverse");
        assert!(err.contains("exact inverse"), "{err}");
        let mut wrong_record = reversal_found;
        wrong_record.journal.id = "reversal-other".to_owned();
        assert!(confirm_reverse(&reversed, &draft, &original_found, &wrong_record).is_err());
        let notice = reverse_notice(&reversed, "JV-1", draft.debit_minor, &draft.currency);
        assert!(notice.contains("reversal-k1"), "{notice}");
        assert!(notice.contains("JV-1"), "{notice}");
        assert!(notice.contains("100.00 THB"), "{notice}");
    }

    #[test]
    fn post_gate_mirrors_server_predicate() {
        let open = full_detail("draft", "manual", None, false, 3, balanced_lines());
        assert!(can_post(&open));
        assert_eq!(post_note(&open), None);
        assert!(can_post(&full_detail(
            "in_review",
            "manual",
            None,
            false,
            3,
            balanced_lines()
        )));
        assert!(can_post(&full_detail(
            "draft",
            "opening_import",
            None,
            true,
            3,
            balanced_lines()
        )));
        let posted = full_detail("posted", "manual", None, false, 4, balanced_lines());
        assert!(!can_post(&posted));
        assert_eq!(
            post_note(&posted).as_deref(),
            Some("This journal is already posted.")
        );
        let reversed = full_detail("reversed", "manual", None, false, 4, balanced_lines());
        assert!(!can_post(&reversed));
        assert_eq!(
            post_note(&reversed).as_deref(),
            Some("This journal was reversed and cannot be posted.")
        );
        assert!(!can_post(&full_detail(
            "draft",
            "manual",
            None,
            false,
            3,
            vec![
                line("1000", "Cash", 10_000, 0),
                line("4000", "Sales", 0, 9_000),
            ]
        )));
        assert!(!can_post(&full_detail(
            "draft",
            "manual",
            None,
            false,
            0,
            balanced_lines()
        )));
        assert!(!can_post(&full_detail(
            "draft",
            "manual",
            None,
            false,
            3,
            vec![line("1000", "Cash", 100, 100)]
        )));
    }

    #[test]
    fn build_post_snapshots_exact_journal() {
        let detail = full_detail("draft", "manual", None, false, 3, balanced_lines());
        let draft = build_post(&detail).expect("draft");
        assert_eq!(draft.journal_id, "j1");
        assert_eq!(draft.expected_version, 3);
        assert_eq!(draft.entry_date, "2026-01-15");
        assert_eq!(draft.currency, "THB");
        assert_eq!(draft.debit_minor, 10_000);
        assert_eq!(draft.credit_minor, 10_000);
        assert_eq!(draft.original_lines.len(), 2);
        let posted_detail = full_detail("posted", "manual", None, false, 4, balanced_lines());
        assert!(build_post(&posted_detail).is_err());
        let thin = full_detail(
            "draft",
            "manual",
            None,
            false,
            3,
            vec![line("1000", "Cash", 10_000, 0)],
        );
        let err = build_post(&thin).expect_err("unbalanced");
        assert!(err.contains("balanced"), "{err}");
    }

    #[test]
    fn confirm_post_requires_exact_re_read() {
        let detail = full_detail("draft", "manual", None, false, 3, balanced_lines());
        let draft = build_post(&detail).expect("draft");
        let posted = PostedJournal {
            id: "j1".to_owned(),
            status: "posted".to_owned(),
            version: 4,
        };
        let found = full_detail("posted", "manual", None, false, 4, balanced_lines());
        assert!(confirm_post(&posted, &draft, &found).is_ok());
        let still_draft = full_detail("draft", "manual", None, false, 3, balanced_lines());
        let err = confirm_post(&posted, &draft, &still_draft).expect_err("draft");
        assert!(err.contains("not posted"), "{err}");
        let stale = full_detail("posted", "manual", None, false, 3, balanced_lines());
        let err = confirm_post(&posted, &draft, &stale).expect_err("version");
        assert!(err.contains("version differs"), "{err}");
        let short = full_detail(
            "posted",
            "manual",
            None,
            false,
            4,
            vec![
                line("1000", "Cash", 9_000, 0),
                line("4000", "Sales", 0, 9_000),
            ],
        );
        let err = confirm_post(&posted, &draft, &short).expect_err("totals");
        assert!(err.contains("totals"), "{err}");
        let mut swapped = found.clone();
        swapped.lines = vec![
            line("1000", "Cash", 0, 10_000),
            line("4000", "Sales", 10_000, 0),
        ];
        let err = confirm_post(&posted, &draft, &swapped).expect_err("lines");
        assert!(err.contains("lines"), "{err}");
        let notice = post_notice(&posted, "JV-1", draft.debit_minor, &draft.currency);
        assert!(notice.contains("JV-1"), "{notice}");
        assert!(notice.contains("version 4"), "{notice}");
        assert!(notice.contains("100.00 THB"), "{notice}");
    }

    fn refund(status: &str, version: i64, access: Access, can_approve: bool) -> RefundDetail {
        RefundDetail {
            refund: Refund {
                id: "rf1".to_owned(),
                number: "RET-1".to_owned(),
                counterparty: "Acme".to_owned(),
                amount_minor: 12_500,
                outstanding_minor: 12_500,
                currency: "THB".to_owned(),
                status: status.to_owned(),
                direction: "outgoing".to_owned(),
                version,
                beneficiary_name: None,
                beneficiary_account: None,
            },
            instructions: Vec::new(),
            can_approve,
            can_pay: false,
            can_review_exception: can_approve,
            access,
        }
    }

    #[test]
    fn refund_row_uses_number_then_id() {
        let detail = refund("pending", 2, full_access(), true);
        let row = refund_row(&detail.refund);
        assert_eq!(row.title, "RET-1");
        assert_eq!(row.sub, "Acme · pending");
        assert_eq!(row.amount, "125.00 THB");
        let page = RefundPage {
            items: vec![detail.refund.clone()],
            access: full_access(),
        };
        assert_eq!(refund_rows(&page).len(), 1);
        let mut bare = detail.refund.clone();
        bare.number = String::new();
        assert_eq!(refund_row(&bare).title, "rf1");
    }

    #[test]
    fn approve_gate_mirrors_server_predicate() {
        assert!(can_approve_refund(&refund(
            "pending",
            2,
            full_access(),
            true
        )));
        assert!(!can_approve_refund(&refund(
            "pending",
            2,
            viewer_access(),
            true
        )));
        assert!(
            approve_note(&refund("pending", 2, viewer_access(), true))
                .expect("perm note")
                .contains("finance.approve")
        );
        assert!(!can_approve_refund(&refund(
            "pending",
            2,
            full_access(),
            false
        )));
        assert!(
            approve_note(&refund("pending", 2, full_access(), false))
                .expect("independent note")
                .contains("creator or return requester")
        );
        assert!(!can_approve_refund(&refund(
            "approved",
            3,
            full_access(),
            true
        )));
        assert_eq!(
            approve_note(&refund("approved", 3, full_access(), true)).as_deref(),
            Some("This refund is already approved.")
        );
        assert_eq!(
            approve_note(&refund("settled", 3, full_access(), true)).as_deref(),
            Some("This refund is settled.")
        );
        assert!(!can_approve_refund(&refund(
            "pending",
            0,
            full_access(),
            true
        )));
    }

    #[test]
    fn build_approve_snapshots_exact_refund() {
        let detail = refund("pending", 2, full_access(), true);
        let draft =
            build_approve(&detail, "  Verified return ", " Acme Co ", " 123-456 ").expect("draft");
        assert_eq!(draft.refund_id, "rf1");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.reason, "Verified return");
        assert_eq!(draft.beneficiary_name, "Acme Co");
        assert_eq!(draft.beneficiary_account, "123-456");
        assert_eq!(draft.amount_minor, 12_500);
        assert!(build_approve(&detail, "ab", "Acme Co", "123-456").is_err());
        assert!(build_approve(&detail, "Verified return", "A", "123-456").is_err());
        assert!(build_approve(&detail, "Verified return", "Acme Co", "12").is_err());
        let viewer = refund("pending", 2, viewer_access(), true);
        let err = build_approve(&viewer, "Verified return", "Acme Co", "123-456")
            .expect_err("viewer cannot approve");
        assert!(err.contains("finance.approve"), "{err}");
        let creator = refund("pending", 2, full_access(), false);
        let err = build_approve(&creator, "Verified return", "Acme Co", "123-456")
            .expect_err("creator cannot approve");
        assert!(err.contains("creator"), "{err}");
    }

    #[test]
    fn confirm_approve_requires_exact_re_read() {
        let detail = refund("pending", 2, full_access(), true);
        let draft = build_approve(&detail, "Verified return", "Acme Co", "123-456").expect("draft");
        let approved = ApprovedRefund {
            id: "rf1".to_owned(),
            status: "approved".to_owned(),
            version: 3,
        };
        let mut found = refund("approved", 3, full_access(), false);
        found.refund.beneficiary_name = Some("Acme Co".to_owned());
        found.refund.beneficiary_account = Some("123-456".to_owned());
        assert!(confirm_approve(&approved, &draft, &found).is_ok());
        let still_pending = refund("pending", 2, full_access(), true);
        let err = confirm_approve(&approved, &draft, &still_pending).expect_err("pending");
        assert!(err.contains("not approved"), "{err}");
        let mut wrong_beneficiary = found.clone();
        wrong_beneficiary.refund.beneficiary_account = Some("999".to_owned());
        let err = confirm_approve(&approved, &draft, &wrong_beneficiary).expect_err("beneficiary");
        assert!(err.contains("beneficiary account"), "{err}");
        let mut wrong_version = found.clone();
        wrong_version.refund.version = 2;
        let err = confirm_approve(&approved, &draft, &wrong_version).expect_err("version");
        assert!(err.contains("version differs"), "{err}");
        let notice = approve_notice(&approved, "RET-1", draft.amount_minor, &draft.currency);
        assert!(notice.contains("RET-1"), "{notice}");
        assert!(notice.contains("version 3"), "{notice}");
        assert!(notice.contains("125.00 THB"), "{notice}");
    }

    fn payable_refund() -> RefundDetail {
        let mut detail = refund("approved", 3, full_access(), false);
        detail.can_pay = true;
        detail
    }

    fn payout_context(version: i64) -> RefundPayoutContext {
        RefundPayoutContext {
            refund_id: "rf1".to_owned(),
            status: "approved".to_owned(),
            version,
            outstanding_minor: 12_500,
            currency: "THB".to_owned(),
            return_date: Some("2026-01-10".to_owned()),
            can_pay: true,
            accounts: vec![RefundAccountRef {
                id: "cash-1".to_owned(),
                code: "1010".to_owned(),
                name: "Cash THB".to_owned(),
                category: None,
            }],
            fx_accounts: vec![
                RefundAccountRef {
                    id: "fx-gain-1".to_owned(),
                    code: "8010".to_owned(),
                    name: "FX gain".to_owned(),
                    category: Some("other_income".to_owned()),
                },
                RefundAccountRef {
                    id: "fx-loss-1".to_owned(),
                    code: "8020".to_owned(),
                    name: "FX loss".to_owned(),
                    category: Some("other_expense".to_owned()),
                },
            ],
            access: full_access(),
        }
    }

    #[test]
    fn refund_prepare_gate_mirrors_server_predicate() {
        assert!(can_prepare_refund(&payable_refund()));
        assert_eq!(refund_prepare_note(&payable_refund()), None);
        let mut pending = refund("pending", 2, full_access(), true);
        pending.can_pay = true;
        assert!(!can_prepare_refund(&pending));
        assert!(
            refund_prepare_note(&pending)
                .expect("approve first note")
                .contains("Approve this refund first")
        );
        let mut creator = payable_refund();
        creator.can_pay = false;
        assert!(!can_prepare_refund(&creator));
        assert!(
            refund_prepare_note(&creator)
                .expect("treasury note")
                .contains("finance.pay")
        );
        let mut viewer = payable_refund();
        viewer.access = viewer_access();
        assert!(!can_prepare_refund(&viewer));
        assert!(
            refund_prepare_note(&viewer)
                .expect("role note")
                .contains("finance.read and finance.pay")
        );
        let mut settled = payable_refund();
        settled.refund.status = "settled".to_owned();
        assert_eq!(
            refund_prepare_note(&settled).as_deref(),
            Some("This refund is settled.")
        );
        let mut unversioned = payable_refund();
        unversioned.refund.version = 0;
        assert!(!can_prepare_refund(&unversioned));
    }

    #[test]
    fn build_refund_prepare_snapshots_and_rejects() {
        let detail = payable_refund();
        let context = payout_context(3);
        let draft = build_refund_prepare(&detail, &context, "125.00", "2026-01-15", "cash-1", "", "")
            .expect("draft");
        assert_eq!(draft.refund_id, "rf1");
        assert_eq!(draft.expected_version, 3);
        assert_eq!(draft.amount_minor, 12_500);
        assert_eq!(draft.planned_date, "2026-01-15");
        assert_eq!(draft.cash_account_id, "cash-1");
        assert_eq!(draft.fx_gain_account_id, None);
        let with_fx = build_refund_prepare(
            &detail,
            &context,
            "125.00",
            "2026-01-15",
            "cash-1",
            "fx-gain-1",
            "fx-loss-1",
        )
        .expect("draft with fx");
        assert_eq!(with_fx.fx_gain_account_id.as_deref(), Some("fx-gain-1"));
        assert_eq!(with_fx.fx_loss_account_id.as_deref(), Some("fx-loss-1"));
        let input = refund_instruction_input(&with_fx);
        assert_eq!(input.amount, "125.00");
        assert_eq!(input.cash_account_id, "cash-1");
        assert!(build_refund_prepare(&detail, &context, "0", "2026-01-15", "cash-1", "", "").is_err());
        let err = build_refund_prepare(&detail, &context, "125.01", "2026-01-15", "cash-1", "", "")
            .expect_err("above outstanding");
        assert!(err.contains("exceed"), "{err}");
        assert!(
            build_refund_prepare(&detail, &context, "125.00", "15-01-2026", "cash-1", "", "").is_err()
        );
        let err = build_refund_prepare(&detail, &context, "125.00", "2026-01-09", "cash-1", "", "")
            .expect_err("before return");
        assert!(err.contains("return date"), "{err}");
        assert!(build_refund_prepare(&detail, &context, "125.00", "2026-01-15", "other", "", "").is_err());
        assert!(
            build_refund_prepare(&detail, &context, "125.00", "2026-01-15", "cash-1", "fx-loss-1", "")
                .is_err()
        );
        let stale = payout_context(2);
        let err = build_refund_prepare(&detail, &stale, "125.00", "2026-01-15", "cash-1", "", "")
            .expect_err("stale context");
        assert!(err.contains("changed"), "{err}");
        assert_eq!(refund_fx_gain_candidates(&context).len(), 1);
        assert_eq!(refund_fx_loss_candidates(&context).len(), 1);
        assert_eq!(refund_account_label(&context.accounts[0]), "1010 · Cash THB");
    }

    #[test]
    fn confirm_refund_prepare_requires_exact_instruction() {
        let detail = payable_refund();
        let context = payout_context(3);
        let draft = build_refund_prepare(&detail, &context, "125.00", "2026-01-15", "cash-1", "", "")
            .expect("draft");
        let prepared = PreparedRefundInstruction {
            id: "ri-1".to_owned(),
            obligation_id: "rf1".to_owned(),
            status: "prepared".to_owned(),
            version: 1,
        };
        let mut found = payable_refund();
        found.instructions = vec![crate::port::RefundInstruction {
            id: "ri-1".to_owned(),
            amount_minor: 12_500,
            planned_date: "2026-01-15".to_owned(),
            bank_account: "cash-1".to_owned(),
            status: "prepared".to_owned(),
            version: 1,
        }];
        assert!(confirm_refund_prepare(&prepared, &draft, &found).is_ok());
        let missing = payable_refund();
        let err = confirm_refund_prepare(&prepared, &draft, &missing).expect_err("missing");
        assert!(err.contains("not on the refund record"), "{err}");
        let mut wrong_amount = found.clone();
        wrong_amount.instructions[0].amount_minor = 100;
        let err = confirm_refund_prepare(&prepared, &draft, &wrong_amount).expect_err("amount");
        assert!(err.contains("amount differs"), "{err}");
        let mut wrong_account = found.clone();
        wrong_account.instructions[0].bank_account = "other".to_owned();
        let err = confirm_refund_prepare(&prepared, &draft, &wrong_account).expect_err("account");
        assert!(err.contains("cash account differs"), "{err}");
        let notice = refund_prepare_notice(&prepared, &draft);
        assert!(notice.contains("RET-1"), "{notice}");
        assert!(notice.contains("version 1"), "{notice}");
        assert!(notice.contains("125.00 THB"), "{notice}");
    }

    fn payment(
        status: &str,
        version: i64,
        access: Access,
        created_by: &str,
        approved_by: Option<&str>,
        bank_account: Option<&str>,
        current_user_id: Option<&str>,
    ) -> PaymentDetail {
        PaymentDetail {
            payment: Payment {
                id: "pay1".to_owned(),
                number: "PAY-1".to_owned(),
                kind: "payment".to_owned(),
                counterparty: "Acme".to_owned(),
                payment_date: "2026-01-15".to_owned(),
                amount_minor: 25_000,
                outstanding_minor: 25_000,
                currency: "THB".to_owned(),
                status: status.to_owned(),
            },
            withheld_minor: 0,
            bank_account: bank_account.map(str::to_owned),
            journal_id: None,
            party_id: Some("party-1".to_owned()),
            party_code: Some("ACME".to_owned()),
            settlement_invoice_id: Some("inv1".to_owned()),
            version,
            created_by: created_by.to_owned(),
            approved_by: approved_by.map(str::to_owned),
            released_by: None,
            allocations: Vec::new(),
            access,
            current_user_id: current_user_id.map(str::to_owned),
        }
    }

    #[test]
    fn payment_row_uses_number_then_id() {
        let detail = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        let row = payment_row(&detail.payment);
        assert_eq!(row.title, "PAY-1");
        assert_eq!(row.sub, "Acme · payment · draft");
        assert_eq!(row.amount, "250.00 THB");
        let page = PaymentPage {
            items: vec![detail.payment.clone()],
            access: full_access(),
        };
        assert_eq!(payment_rows(&page).len(), 1);
        let mut bare = detail.payment.clone();
        bare.number = String::new();
        assert_eq!(payment_row(&bare).title, "pay1");
    }

    #[test]
    fn payment_approve_gate_mirrors_server_predicate() {
        let draft = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        assert!(can_approve_payment(&draft));
        assert_eq!(pay_approve_basis(&draft), Some(1));
        let viewer = payment(
            "draft",
            1,
            viewer_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        assert!(!can_approve_payment(&viewer));
        assert!(
            pay_approve_note(&viewer)
                .expect("perm note")
                .contains("finance.approve")
        );
        let creator = payment(
            "draft",
            1,
            full_access(),
            "user-9",
            None,
            None,
            Some("user-9"),
        );
        assert!(!can_approve_payment(&creator));
        assert!(
            pay_approve_note(&creator)
                .expect("creator note")
                .contains("other than the payment creator")
        );
        let approved = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("user-8"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_approve_payment(&approved));
        assert_eq!(
            pay_approve_note(&approved).as_deref(),
            Some("This payment is already approved.")
        );
        let stale = payment(
            "draft",
            0,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        assert!(!can_approve_payment(&stale));
        let in_review = payment(
            "in_review",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        assert!(can_approve_payment(&in_review));
        let no_current = payment("draft", 1, full_access(), "creator", None, None, None);
        assert!(!can_approve_payment(&no_current));
        assert_eq!(pay_approve_basis(&no_current), None);
        let empty_current = payment("draft", 1, full_access(), "creator", None, None, Some(""));
        assert!(!can_approve_payment(&empty_current));
        let empty_actor = payment("draft", 1, full_access(), "", None, None, Some("user-9"));
        assert!(!can_approve_payment(&empty_actor));
    }

    #[test]
    fn payment_release_gate_mirrors_server_predicate() {
        let approved = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(can_release_payment(&approved));
        assert_eq!(pay_release_basis(&approved), Some(2));
        let viewer = payment(
            "approved",
            2,
            viewer_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&viewer));
        assert!(
            pay_release_note(&viewer)
                .expect("perm note")
                .contains("finance.pay")
        );
        let creator = payment(
            "approved",
            2,
            full_access(),
            "user-9",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&creator));
        assert!(
            pay_release_note(&creator)
                .expect("creator note")
                .contains("third person")
        );
        let approver = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("user-9"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&approver));
        let no_bank = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("approver"),
            None,
            Some("user-9"),
        );
        assert!(!can_release_payment(&no_bank));
        assert!(
            pay_release_note(&no_bank)
                .expect("bank note")
                .contains("bank ledger account")
        );
        let draft = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        assert!(!can_release_payment(&draft));
        assert!(
            pay_release_note(&draft)
                .expect("draft note")
                .contains("must be approved")
        );
        let released = payment(
            "released",
            3,
            full_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert_eq!(
            pay_release_note(&released).as_deref(),
            Some("This payment is already released.")
        );
        let no_current = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            None,
        );
        assert!(!can_release_payment(&no_current));
        let empty_current = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            Some(""),
        );
        assert!(!can_release_payment(&empty_current));
        let no_approver = payment(
            "approved",
            2,
            full_access(),
            "creator",
            None,
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&no_approver));
        let empty_approver = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some(""),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&empty_approver));
        let empty_creator = payment(
            "approved",
            2,
            full_access(),
            "",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(!can_release_payment(&empty_creator));
    }

    #[test]
    fn build_pay_decision_snapshots_and_rejects_blank_proof() {
        let draft_detail = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        let draft =
            build_pay_decision(&draft_detail, true, "  Bank advice checked ").expect("draft");
        assert_eq!(draft.payment_id, "pay1");
        assert_eq!(draft.expected_version, 1);
        assert!(draft.approve);
        assert_eq!(draft.proof, "Bank advice checked");
        assert_eq!(draft.amount_minor, 25_000);
        assert!(build_pay_decision(&draft_detail, true, "   ").is_err());
        let viewer = payment(
            "draft",
            1,
            viewer_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        let err = build_pay_decision(&viewer, true, "Evidence").expect_err("viewer cannot approve");
        assert!(err.contains("finance.approve"), "{err}");
        let approved = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("approver"),
            Some("bank-1"),
            Some("user-9"),
        );
        let release = build_pay_decision(&approved, false, "Treasury released").expect("release");
        assert!(!release.approve);
        assert_eq!(release.expected_version, 2);
        assert!(build_pay_decision(&approved, false, "").is_err());
        let err =
            build_pay_decision(&draft_detail, false, "Evidence").expect_err("draft cannot release");
        assert!(err.contains("must be approved"), "{err}");
    }

    #[test]
    fn confirm_pay_decision_requires_exact_re_read() {
        let draft_detail = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        let draft = build_pay_decision(&draft_detail, true, "Evidence").expect("draft");
        let decided = DecidedPayment {
            id: "pay1".to_owned(),
            status: "approved".to_owned(),
            version: 2,
            bank_evidence_required: false,
        };
        let found = payment(
            "approved",
            2,
            full_access(),
            "creator",
            Some("user-9"),
            Some("bank-1"),
            Some("user-9"),
        );
        assert!(confirm_pay_decision(&decided, &draft, &found).is_ok());
        let still_draft = payment(
            "draft",
            1,
            full_access(),
            "creator",
            None,
            None,
            Some("user-9"),
        );
        let err = confirm_pay_decision(&decided, &draft, &still_draft).expect_err("draft");
        assert!(err.contains("status differs"), "{err}");
        let mut wrong_version = found.clone();
        wrong_version.version = 1;
        let err = confirm_pay_decision(&decided, &draft, &wrong_version).expect_err("version");
        assert!(err.contains("version differs"), "{err}");
        let notice = pay_decision_notice(&decided, &draft);
        assert!(notice.contains("PAY-1"), "{notice}");
        assert!(notice.contains("version 2"), "{notice}");
        assert!(notice.contains("250.00 THB"), "{notice}");
    }

    fn accrual_schedule(status: &str, version: i64, created_by: &str) -> AccrualSchedule {
        AccrualSchedule {
            id: "sched-1".to_owned(),
            description: "Monthly rent accrual".to_owned(),
            debit_account_id: "acct-debit".to_owned(),
            credit_account_id: "acct-credit".to_owned(),
            debit_code: "6100".to_owned(),
            debit_name: "Rent expense".to_owned(),
            credit_code: "2100".to_owned(),
            credit_name: "Accrued liabilities".to_owned(),
            currency: "THB".to_owned(),
            total_minor: 120_050,
            start_date: "2025-01-01".to_owned(),
            end_date: "2025-12-01".to_owned(),
            next_run_date: "2025-01-01".to_owned(),
            frequency: "monthly".to_owned(),
            status: status.to_owned(),
            version,
            created_by: created_by.to_owned(),
        }
    }

    fn accrual_run(
        status: &str,
        version: i64,
        prepared_by: &str,
        schedule_version: i64,
    ) -> AccrualRun {
        AccrualRun {
            id: "run-1".to_owned(),
            schedule_id: "sched-1".to_owned(),
            description: "Monthly rent accrual".to_owned(),
            period_start: "2025-01-01".to_owned(),
            period_end: "2025-01-31".to_owned(),
            amount_minor: 10_004,
            currency: "THB".to_owned(),
            journal_id: "journal-1".to_owned(),
            schedule_version,
            status: status.to_owned(),
            version,
            prepared_by: prepared_by.to_owned(),
        }
    }

    fn accrual_workspace(
        schedule: AccrualSchedule,
        access: Access,
        current: Option<&str>,
    ) -> AccrualWorkspace {
        AccrualWorkspace {
            schedules: vec![schedule],
            runs: Vec::new(),
            accounts: vec![
                AccrualAccount {
                    id: "acct-debit".to_owned(),
                    code: "6100".to_owned(),
                    name: "Rent expense".to_owned(),
                    currency: "THB".to_owned(),
                },
                AccrualAccount {
                    id: "acct-credit".to_owned(),
                    code: "2100".to_owned(),
                    name: "Accrued liabilities".to_owned(),
                    currency: "THB".to_owned(),
                },
            ],
            access,
            current_user_id: current.map(ToOwned::to_owned),
        }
    }

    #[test]
    fn accrual_approve_gate_mirrors_server_predicate() {
        let schedule = accrual_schedule("draft", 1, "creator");
        let workspace = accrual_workspace(schedule.clone(), full_access(), Some("user-9"));
        assert!(can_approve_accrual(&schedule, &workspace));
        assert_eq!(accrual_approve_basis(&schedule, Some("user-9")), Some(1));
        let creator_ws = accrual_workspace(schedule.clone(), full_access(), Some("creator"));
        assert!(!can_approve_accrual(&schedule, &creator_ws));
        assert!(
            accrual_approve_note(&schedule, &creator_ws)
                .expect("creator note")
                .contains("other than the schedule creator")
        );
        let viewer_ws = accrual_workspace(schedule.clone(), viewer_access(), Some("user-9"));
        assert!(!can_approve_accrual(&schedule, &viewer_ws));
        assert!(
            accrual_approve_note(&schedule, &viewer_ws)
                .expect("perm note")
                .contains("finance.approve")
        );
        let active = accrual_schedule("active", 2, "creator");
        let active_ws = accrual_workspace(active.clone(), full_access(), Some("user-9"));
        assert!(!can_approve_accrual(&active, &active_ws));
        assert_eq!(
            accrual_approve_note(&active, &active_ws).as_deref(),
            Some("This accrual schedule is already active.")
        );
        let no_current_ws = accrual_workspace(schedule.clone(), full_access(), None);
        assert!(!can_approve_accrual(&schedule, &no_current_ws));
        assert_eq!(accrual_approve_basis(&schedule, None), None);
        let empty_current_ws = accrual_workspace(schedule.clone(), full_access(), Some(""));
        assert!(!can_approve_accrual(&schedule, &empty_current_ws));
        let empty_actor = accrual_schedule("draft", 1, "");
        let empty_actor_ws = accrual_workspace(empty_actor.clone(), full_access(), Some("user-9"));
        assert!(!can_approve_accrual(&empty_actor, &empty_actor_ws));
    }

    #[test]
    fn accrual_cancel_prepare_and_post_gates() {
        let draft = accrual_schedule("draft", 1, "creator");
        let workspace = accrual_workspace(draft.clone(), full_access(), Some("user-9"));
        assert!(can_cancel_accrual(&draft, &workspace));
        let viewer_ws = accrual_workspace(draft.clone(), viewer_access(), Some("user-9"));
        assert!(!can_cancel_accrual(&draft, &viewer_ws));
        assert!(
            accrual_cancel_note(&draft, &viewer_ws)
                .expect("cancel note")
                .contains("finance.write")
        );
        assert!(!can_prepare_accrual(&draft, &workspace));
        assert!(
            accrual_prepare_note(&draft, &workspace)
                .expect("prepare note")
                .contains("Approve this accrual schedule")
        );
        let active = accrual_schedule("active", 2, "creator");
        let mut active_ws = accrual_workspace(active.clone(), full_access(), Some("user-9"));
        assert!(can_prepare_accrual(&active, &active_ws));
        let run = accrual_run("prepared", 1, "preparer", 2);
        active_ws.runs = vec![run.clone()];
        assert!(!can_prepare_accrual(&active, &active_ws));
        assert!(
            accrual_prepare_note(&active, &active_ws)
                .expect("prepared exists note")
                .contains("prepared run already exists")
        );
        assert!(build_accrual_prepare(&active, &active_ws).is_err());
        assert!(can_post_accrual(&run, &active_ws));
        assert_eq!(accrual_post_basis(&run, &active_ws), Some(1));
        let mut self_ws = active_ws.clone();
        self_ws.current_user_id = Some("preparer".to_owned());
        assert!(!can_post_accrual(&run, &self_ws));
        assert!(
            accrual_post_note(&run, &self_ws)
                .expect("self note")
                .contains("other than the run preparer")
        );
        let mut changed_ws = active_ws.clone();
        changed_ws.schedules[0].version = 3;
        assert!(!can_post_accrual(&run, &changed_ws));
        let mut viewer_post_ws = active_ws.clone();
        viewer_post_ws.access = viewer_access();
        assert!(!can_post_accrual(&run, &viewer_post_ws));
        assert!(
            accrual_post_note(&run, &viewer_post_ws)
                .expect("post perm note")
                .contains("finance.approve")
        );
        let posted = accrual_run("posted", 2, "preparer", 2);
        assert_eq!(
            accrual_post_note(&posted, &active_ws).as_deref(),
            Some("This accrual run is already posted.")
        );
        let mut no_current_ws = active_ws.clone();
        no_current_ws.current_user_id = None;
        assert!(!can_post_accrual(&run, &no_current_ws));
        let mut empty_current_ws = active_ws.clone();
        empty_current_ws.current_user_id = Some(String::new());
        assert!(!can_post_accrual(&run, &empty_current_ws));
        let empty_preparer = accrual_run("prepared", 1, "", 2);
        assert!(!can_post_accrual(&empty_preparer, &active_ws));
    }

    #[test]
    fn accrual_builders_snapshot_and_reject() {
        let schedule = accrual_schedule("draft", 1, "creator");
        let workspace = accrual_workspace(schedule.clone(), full_access(), Some("user-9"));
        let draft = build_accrual_decision(&schedule, &workspace, true, "  Reviewed the schedule ")
            .expect("draft");
        assert_eq!(draft.expected_version, 1);
        assert!(draft.approve);
        assert_eq!(draft.reason, "Reviewed the schedule");
        assert!(build_accrual_decision(&schedule, &workspace, true, "no").is_err());
        let cancel = build_accrual_decision(&schedule, &workspace, false, "No longer needed")
            .expect("cancel");
        assert!(!cancel.approve);
        let viewer_ws = accrual_workspace(schedule.clone(), viewer_access(), Some("user-9"));
        assert!(build_accrual_decision(&schedule, &viewer_ws, true, "Reviewed").is_err());
        let created_draft = build_accrual_create(
            &full_access(),
            "acct-debit",
            "acct-credit",
            "thb",
            "1200.50",
            "2025-01-01",
            "2025-12-01",
            "monthly",
            "Monthly rent accrual",
        )
        .expect("create draft");
        assert_eq!(created_draft.input.currency, "thb");
        assert!(
            build_accrual_create(
                &viewer_access(),
                "acct-debit",
                "acct-credit",
                "THB",
                "1200.50",
                "2025-01-01",
                "2025-12-01",
                "monthly",
                "Monthly rent accrual",
            )
            .is_err()
        );
        assert!(
            build_accrual_create(
                &full_access(),
                "acct-debit",
                "acct-debit",
                "THB",
                "1200.50",
                "2025-01-01",
                "2025-12-01",
                "monthly",
                "Monthly rent accrual",
            )
            .is_err()
        );
    }

    #[test]
    fn accrual_confirms_require_exact_re_read() {
        let schedule = accrual_schedule("draft", 1, "creator");
        let workspace = accrual_workspace(schedule.clone(), full_access(), Some("user-9"));
        let draft = build_accrual_decision(&schedule, &workspace, true, "Reviewed").expect("draft");
        let decided = DecidedAccrual {
            id: "sched-1".to_owned(),
            status: "active".to_owned(),
            version: 2,
        };
        let mut found = workspace.clone();
        found.schedules[0].status = "active".to_owned();
        found.schedules[0].version = 2;
        assert!(confirm_accrual_decision(&decided, &draft, &found).is_ok());
        assert!(confirm_accrual_decision(&decided, &draft, &workspace).is_err());
        let created = CreatedAccrual {
            id: "sched-1".to_owned(),
            description: "Monthly rent accrual".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            period_count: 12,
            total: "1200.50".to_owned(),
        };
        let create_draft = build_accrual_create(
            &full_access(),
            "acct-debit",
            "acct-credit",
            "THB",
            "1200.50",
            "2025-01-01",
            "2025-12-01",
            "monthly",
            "Monthly rent accrual",
        )
        .expect("create draft");
        assert!(confirm_accrual_create(&created, &create_draft, &workspace).is_ok());
        let mut wrong_total = workspace.clone();
        wrong_total.schedules[0].total_minor = 1;
        assert!(confirm_accrual_create(&created, &create_draft, &wrong_total).is_err());
        let active = accrual_schedule("active", 2, "creator");
        let mut post_ws = accrual_workspace(active, full_access(), Some("user-9"));
        let run = accrual_run("prepared", 1, "preparer", 2);
        post_ws.runs = vec![run.clone()];
        let post_draft =
            build_accrual_post(&run, &post_ws, "Posted after review").expect("post draft");
        let posted = PostedAccrualRun {
            id: "run-1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            journal_id: "journal-1".to_owned(),
        };
        let mut found_post = post_ws.clone();
        found_post.runs[0].status = "posted".to_owned();
        found_post.runs[0].version = 2;
        assert!(confirm_accrual_post(&posted, &post_draft, &found_post).is_ok());
        assert!(confirm_accrual_post(&posted, &post_draft, &post_ws).is_err());
        let prepared = PreparedAccrualRun {
            id: "run-1".to_owned(),
            schedule_id: "sched-1".to_owned(),
            journal_id: "journal-1".to_owned(),
            period_start: "2025-01-01".to_owned(),
            period_end: "2025-01-31".to_owned(),
            amount_minor: 10_004,
            status: "prepared".to_owned(),
            version: 1,
        };
        let prepare_draft = AccrualPrepareDraft {
            schedule_id: "sched-1".to_owned(),
            description: "Monthly rent accrual".to_owned(),
        };
        assert!(confirm_accrual_prepare(&prepared, &prepare_draft, &post_ws).is_ok());
        assert!(confirm_accrual_prepare(&prepared, &prepare_draft, &workspace).is_err());
    }

    #[test]
    fn accrual_rows_summary_and_tab() {
        let schedule = accrual_schedule("draft", 1, "creator");
        let row = accrual_row(&schedule);
        assert_eq!(row.title, "Monthly rent accrual");
        assert_eq!(row.amount, "1,200.50 THB");
        assert!(row.sub.contains("draft"));
        assert!(row.sub.contains("Monthly"));
        let mut workspace = accrual_workspace(schedule, full_access(), Some("user-9"));
        workspace.runs = vec![accrual_run("prepared", 1, "preparer", 1)];
        let summary = accrual_summary(&workspace);
        assert!(summary.contains("1 schedules"), "{summary}");
        assert!(summary.contains("1 prepared"), "{summary}");
        assert_eq!(accrual_runs_for(&workspace, "sched-1").len(), 1);
        assert_eq!(accrual_runs_for(&workspace, "other").len(), 0);
        assert_eq!(
            accrual_account_label(&workspace, "acct-debit"),
            "6100 · Rent expense"
        );
        assert_eq!(accrual_account_label(&workspace, "missing"), "missing");
        assert_eq!(finance_tab("accruals"), Some(FinanceTab::Accruals));
        assert_eq!(FinanceTab::Accruals.id(), "accruals");
        assert_eq!(FinanceTab::Accruals.label(), "Accruals");
        assert_eq!(FinanceTab::ALL.len(), 13);
    }

    fn year_closing(status: &str, version: i64, prepared_by: &str) -> YearClosing {
        YearClosing {
            id: "closing-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            start_date: "2026-04-01".to_owned(),
            end_date: "2027-03-31".to_owned(),
            period_id: "period-1".to_owned(),
            retained_earnings_account_id: "account-1".to_owned(),
            profit_minor: 12500,
            status: status.to_owned(),
            journal_id: None,
            reason: "Close the fiscal year now".to_owned(),
            prepared_by: prepared_by.to_owned(),
            reviewed_by: None,
            version,
        }
    }

    fn year_workspace(
        closing: YearClosing,
        access: Access,
        current: Option<&str>,
    ) -> YearClosingWorkspace {
        YearClosingWorkspace {
            closings: vec![closing],
            accounts: vec![
                YearClosingAccount {
                    id: "account-1".to_owned(),
                    code: "3200".to_owned(),
                    name: "Retained earnings".to_owned(),
                    category: "equity".to_owned(),
                    status: "active".to_owned(),
                },
                YearClosingAccount {
                    id: "account-2".to_owned(),
                    code: "4000".to_owned(),
                    name: "Revenue".to_owned(),
                    category: "revenue".to_owned(),
                    status: "active".to_owned(),
                },
                YearClosingAccount {
                    id: "account-3".to_owned(),
                    code: "3900".to_owned(),
                    name: "Old equity".to_owned(),
                    category: "equity".to_owned(),
                    status: "inactive".to_owned(),
                },
            ],
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    #[test]
    fn year_rows_summary_accounts_and_tab() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing.clone(), full_access(), Some("user-2"));
        let row = year_row(&closing, "THB");
        assert_eq!(row.title, "2026-04-01 to 2027-03-31");
        assert_eq!(row.amount, "125.00 THB");
        assert!(row.sub.contains("draft"));
        assert_eq!(year_rows(&workspace, "THB").len(), 1);
        let summary = year_summary(&workspace);
        assert!(summary.contains("1 closings"), "{summary}");
        assert!(summary.contains("1 draft"), "{summary}");
        assert!(summary.contains("0 posted"), "{summary}");
        assert_eq!(
            year_account_label(&workspace, "account-1"),
            "3200 · Retained earnings"
        );
        assert_eq!(year_retained_accounts(&workspace).len(), 1);
        assert_eq!(year_retained_accounts(&workspace)[0].id, "account-1");
        assert_eq!(finance_tab("year-closings"), Some(FinanceTab::YearClosings));
        assert_eq!(FinanceTab::YearClosings.id(), "year-closings");
        assert_eq!(FinanceTab::YearClosings.label(), "Fiscal closings");
    }

    #[test]
    fn year_decide_gating_matches_server_permissions() {
        let closing = year_closing("draft", 1, "user-1");
        let reviewer = year_workspace(closing.clone(), full_access(), Some("user-2"));
        assert!(can_decide_year(&closing, &reviewer, "post"));
        assert!(can_decide_year(&closing, &reviewer, "reject"));
        assert!(can_decide_year(&closing, &reviewer, "cancel"));
        assert_eq!(year_decide_note(&closing, &reviewer, "post"), None);
        let preparer = year_workspace(closing.clone(), full_access(), Some("user-1"));
        assert!(!can_decide_year(&closing, &preparer, "post"));
        assert!(!can_decide_year(&closing, &preparer, "reject"));
        assert!(can_decide_year(&closing, &preparer, "cancel"));
        assert!(
            year_decide_note(&closing, &preparer, "post")
                .expect("self note")
                .contains("other than the preparer")
        );
        let viewer = year_workspace(closing.clone(), viewer_access(), Some("user-2"));
        assert!(!can_decide_year(&closing, &viewer, "post"));
        assert!(!can_decide_year(&closing, &viewer, "cancel"));
        assert!(
            year_decide_note(&closing, &viewer, "post")
                .expect("approve note")
                .contains("finance.approve")
        );
        let approve_only = Access {
            read: true,
            write: false,
            approve: true,
            pay: false,
            role: Some("reviewer".to_owned()),
        };
        let approver_only = year_workspace(closing.clone(), approve_only, Some("user-2"));
        assert!(can_decide_year(&closing, &approver_only, "post"));
        assert!(!can_decide_year(&closing, &approver_only, "cancel"));
        let write_only = Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        };
        let writer_other = year_workspace(closing.clone(), write_only.clone(), Some("user-2"));
        assert!(!can_decide_year(&closing, &writer_other, "cancel"));
        assert!(
            year_decide_note(&closing, &writer_other, "cancel")
                .expect("cancel note")
                .contains("finance.approve")
        );
        let writer_self = year_workspace(closing.clone(), write_only, Some("user-1"));
        assert!(can_decide_year(&closing, &writer_self, "cancel"));
        let mut posted = closing.clone();
        posted.status = "posted".to_owned();
        let posted_ws = year_workspace(posted.clone(), full_access(), Some("user-2"));
        assert!(!can_decide_year(&posted, &posted_ws, "post"));
        assert!(
            year_decide_note(&posted, &posted_ws, "post")
                .expect("posted note")
                .contains("already posted")
        );
        let unknown = year_workspace(closing.clone(), full_access(), None);
        assert!(!can_decide_year(&closing, &unknown, "post"));
        assert!(!can_decide_year(&closing, &reviewer, "bogus"));
    }

    #[test]
    fn year_decision_build_notice_and_confirm() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing.clone(), full_access(), Some("user-2"));
        let draft =
            build_year_decision(&closing, &workspace, "post", "Independent review complete")
                .expect("draft");
        assert_eq!(draft.expected_version, 1);
        assert_eq!(draft.action, "post");
        assert!(build_year_decision(&closing, &workspace, "post", "Short").is_err());
        assert!(
            build_year_decision(&closing, &workspace, "bogus", "Independent review complete")
                .is_err()
        );
        let viewer = year_workspace(closing.clone(), viewer_access(), Some("user-2"));
        assert!(
            build_year_decision(&closing, &viewer, "post", "Independent review complete").is_err()
        );
        let decided = DecidedYearClosing {
            id: "closing-1".to_owned(),
            status: "posted".to_owned(),
            version: 2,
            profit_minor: 12500,
            journal_id: Some("journal-1".to_owned()),
        };
        assert!(year_decision_notice(&decided, &draft).contains("status posted"));
        let mut found = workspace.clone();
        found.closings[0].status = "posted".to_owned();
        found.closings[0].version = 2;
        found.closings[0].journal_id = Some("journal-1".to_owned());
        assert!(confirm_year_decision(&decided, &draft, &found).is_ok());
        assert!(confirm_year_decision(&decided, &draft, &workspace).is_err());
        let mut wrong = decided.clone();
        wrong.id = "closing-2".to_owned();
        assert!(confirm_year_decision(&wrong, &draft, &found).is_err());
    }

    #[test]
    fn year_prepare_build_notice_and_confirm() {
        let closing = year_closing("draft", 1, "user-1");
        let workspace = year_workspace(closing, full_access(), Some("user-1"));
        let draft = build_year_prepare(
            &workspace,
            "chart-1",
            "period-1",
            "account-1",
            "2026-04-01",
            "2027-03-31",
            "Close the fiscal year now",
        )
        .expect("draft");
        assert_eq!(draft.input.chart_id, "chart-1");
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "period-1",
                "account-2",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "period-1",
                "account-3",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            build_year_prepare(
                &workspace,
                "chart-1",
                "",
                "account-1",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        let viewer = year_workspace(
            year_closing("draft", 1, "user-1"),
            viewer_access(),
            Some("user-1"),
        );
        assert!(
            build_year_prepare(
                &viewer,
                "chart-1",
                "period-1",
                "account-1",
                "2026-04-01",
                "2027-03-31",
                "Close the fiscal year now",
            )
            .is_err()
        );
        assert!(
            year_write_note(&viewer.access)
                .expect("note")
                .contains("finance.write")
        );
        let prepared = PreparedYearClosing {
            id: "closing-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            profit_minor: 12500,
            source_fingerprint: "a".repeat(64),
        };
        assert!(year_prepare_notice(&prepared, &draft).contains("profit 125.00"));
        assert!(confirm_year_prepare(&prepared, &draft, &workspace).is_ok());
        let mut changed = workspace.clone();
        changed.closings[0].profit_minor = 1;
        assert!(confirm_year_prepare(&prepared, &draft, &changed).is_err());
    }

    fn period_workspace(
        state: &str,
        access: Access,
        current: Option<&str>,
        close_version: i64,
        started_by: Option<&str>,
        closed_by: Option<&str>,
    ) -> PeriodCloseWorkspace {
        PeriodCloseWorkspace {
            period: crate::port::PeriodClosePeriod {
                id: "period-1".to_owned(),
                name: "April 2026".to_owned(),
                start_date: "2026-04-01".to_owned(),
                end_date: "2026-04-30".to_owned(),
                state: state.to_owned(),
                close_version,
                close_started_by: started_by.map(str::to_owned),
                closed_by: closed_by.map(str::to_owned),
                reconciliation_hash: if state == "open" {
                    None
                } else {
                    Some("hash-1".to_owned())
                },
            },
            readiness: crate::port::PeriodCloseReadiness::default(),
            pending_tax: 0,
            pending_source_tasks: 0,
            supplier_bills: 0,
            supplier_bank: 0,
            refunds: 0,
            reconciliations: Vec::new(),
            vat_ready: None,
            reconciliation_ready: true,
            blockers: 0,
            access,
            current_user_id: current.map(str::to_owned),
        }
    }

    #[test]
    fn period_gates_mirror_server_predicates() {
        let open = period_workspace("open", full_access(), Some("user-1"), 0, None, None);
        assert!(can_begin_period_close(&open));
        assert!(period_begin_note(&open).is_none());
        let begin = build_period_action(&open, "begin", "").expect("begin draft");
        assert_eq!(begin.action, "begin");
        assert_eq!(begin.expected_version, None);
        let viewer_open =
            period_workspace("open", viewer_access(), Some("user-1"), 0, None, None);
        assert!(!can_begin_period_close(&viewer_open));
        assert!(
            period_begin_note(&viewer_open)
                .expect("note")
                .contains("finance.write")
        );
        let mut blocked = open.clone();
        blocked.readiness.draft_journals = 2;
        blocked.blockers = 2;
        assert!(!can_begin_period_close(&blocked));
        assert!(period_blocker_line(&blocked).contains("2 draft journals"));
        assert!(build_period_action(&blocked, "begin", "").is_err());

        let closing = period_workspace(
            "closing",
            full_access(),
            Some("preparer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(can_cancel_period_close(&closing));
        assert!(!can_close_period(&closing));
        assert!(
            period_close_note(&closing)
                .expect("note")
                .contains("different person")
        );
        let cancel = build_period_action(&closing, "cancel", "  Preparation was premature  ")
            .expect("cancel draft");
        assert_eq!(cancel.expected_version, Some(1));
        assert_eq!(cancel.text, "Preparation was premature");
        assert!(build_period_action(&closing, "cancel", "ab").is_err());

        let approver = period_workspace(
            "closing",
            full_access(),
            Some("reviewer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(can_close_period(&approver));
        assert!(can_cancel_period_close(&approver));
        let close = build_period_action(&approver, "close", "Reviewed ledgers now").expect("close");
        assert_eq!(close.expected_version, Some(1));
        assert!(build_period_action(&approver, "close", "   ").is_err());
        let write_only = Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        };
        let writer = period_workspace(
            "closing",
            write_only.clone(),
            Some("reviewer-1"),
            1,
            Some("preparer-1"),
            None,
        );
        assert!(!can_close_period(&writer));
        assert!(!can_cancel_period_close(&writer));
        assert!(
            period_close_note(&writer)
                .expect("note")
                .contains("finance.approve")
        );

        let closed_self = period_workspace(
            "closed",
            full_access(),
            Some("closer-1"),
            2,
            Some("preparer-1"),
            Some("closer-1"),
        );
        assert!(!can_reopen_period(&closed_self));
        let closed_other = period_workspace(
            "closed",
            full_access(),
            Some("reviewer-1"),
            2,
            Some("preparer-1"),
            Some("closer-1"),
        );
        assert!(can_reopen_period(&closed_other));
        let reopen = build_period_action(&closed_other, "reopen", "Evidence changed now")
            .expect("reopen draft");
        assert_eq!(reopen.expected_version, Some(2));
    }

    #[test]
    fn period_confirm_and_create_round_trip() {
        let draft = build_period_create(
            &full_access(),
            "  May 2026  ",
            "2026-05-01",
            "2026-05-31",
        )
        .expect("create draft");
        assert_eq!(draft.input.name, "May 2026");
        assert!(build_period_create(&viewer_access(), "May 2026", "2026-05-01", "2026-05-31").is_err());
        assert!(period_write_note(&viewer_access())
            .expect("note")
            .contains("finance.write"));
        let created = CreatedPeriod {
            id: "period-2".to_owned(),
            name: "May 2026".to_owned(),
            start_date: "2026-05-01".to_owned(),
            end_date: "2026-05-31".to_owned(),
            state: "open".to_owned(),
            version: 0,
        };
        assert!(period_create_notice(&created, &draft).contains("May 2026"));
        let found = vec![PeriodRef {
            id: "period-2".to_owned(),
            name: "May 2026".to_owned(),
            start_date: "2026-05-01".to_owned(),
            end_date: "2026-05-31".to_owned(),
            state: "open".to_owned(),
        }];
        assert!(confirm_period_create(&created, &draft, &found).is_ok());
        let mut drifted = found.clone();
        drifted[0].state = "closed".to_owned();
        assert!(confirm_period_create(&created, &draft, &drifted).is_err());

        let approver = period_workspace(
            "closing",
            full_access(),
            Some("reviewer-1"),
            2,
            Some("preparer-1"),
            None,
        );
        let action = build_period_action(&approver, "close", "Reviewed ledgers now")
            .expect("close draft");
        let result = PeriodCloseResult {
            id: "period-1".to_owned(),
            state: "closed".to_owned(),
            version: 3,
            reconciliation_hash: "hash-1".to_owned(),
            readiness: crate::port::PeriodCloseReadiness::default(),
            reconciliations: Vec::new(),
        };
        assert!(period_action_notice(&result, &action).contains("closed"));
        let mut found_ws = approver.clone();
        found_ws.period.state = "closed".to_owned();
        found_ws.period.close_version = 3;
        found_ws.period.closed_by = Some("reviewer-1".to_owned());
        assert!(confirm_period_action(&result, &action, &found_ws).is_ok());
        let mut stale = found_ws.clone();
        stale.period.close_version = 2;
        assert!(confirm_period_action(&result, &action, &stale).is_err());

        let page = PeriodPage {
            items: vec![PeriodRef {
                id: "period-1".to_owned(),
                name: "April 2026".to_owned(),
                start_date: "2026-04-01".to_owned(),
                end_date: "2026-04-30".to_owned(),
                state: "open".to_owned(),
            }],
            access: full_access(),
        };
        let rows = period_rows(&page);
        assert_eq!(rows[0].title, "April 2026");
        assert!(rows[0].sub.contains("open"));
        assert!(period_summary(&page).contains("1 open"));
        assert_eq!(FinanceTab::Periods.id(), "periods");
        assert_eq!(FinanceTab::Periods.label(), "Periods");
        assert_eq!(finance_tab("periods"), Some(FinanceTab::Periods));
        assert!(FinanceTab::ALL.contains(&FinanceTab::Periods));
    }
}
