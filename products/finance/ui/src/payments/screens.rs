use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, BankTransaction, CreatedPayment, DecidedPayment, ExportedPaymentFile,
    IssuedSalesReceipt, SalesReceiptDetail, FinanceError, FinancePort, Invoice,
    JournalDetail, AllocatedPayment, Payment, PaymentCreateInput, PaymentDetail, PaymentPage,
    ReversedPayment, payment_create_amount_minor, payment_create_key, payment_decision_key,
    payment_export_key, payment_allocate_key, payment_reverse_command_key, valid_date,
    validate_decision, validate_payment_allocate, validate_payment_create,
    validate_payment_export, validate_payment_reverse, sales_receipt_issue_key,
};

use super::{
    AppPort, CSS, JournalDetailView, Row, View, bank_transaction_detail, ctx_scope, error_line,
    fail_block, fresh, head, join_bits, money, not_found, period_date_block, record_section,
    sales_receipt_allocation_line, sales_receipt_unapplied_line, view,
};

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

pub fn payment_list_rows(page: &PaymentPage) -> (Vec<Row>, Option<String>) {
    match payment_denied_note(&page.access) {
        Some(note) => (Vec::new(), Some(note)),
        None => (payment_rows(page), None),
    }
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
        && detail.access.read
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
        && (!detail.access.read
            || !detail.access.can_write()
            || !detail.access.can_approve())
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
    pay_release_basis(detail).is_some() && detail.access.read && detail.access.can_pay()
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
    } else if detail.payment.status == "approved"
        && (!detail.access.read || !detail.access.can_pay())
    {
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
pub struct PaymentExportDraft {
    pub payment_id: String,
    pub ids: Vec<String>,
    pub number: String,
    pub payment_date: String,
    pub amount_minor: i64,
    pub currency: String,
    pub bank_account: String,
}

pub fn can_export_payment(detail: &PaymentDetail) -> bool {
    detail.payment.status == "released"
        && detail
            .bank_account
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        && detail.access.read
        && detail.access.can_write()
}

pub fn payment_export_note(detail: &PaymentDetail) -> Option<String> {
    if can_export_payment(detail) {
        None
    } else if detail.payment.status == "settled" {
        Some(
            "This payment is settled and cannot be exported. Only released payments can be exported."
                .to_owned(),
        )
    } else if matches!(detail.payment.status.as_str(), "draft" | "in_review") {
        Some("This payment must be approved and released before it can be exported.".to_owned())
    } else if detail.payment.status == "approved" {
        Some("This payment must be released before it can be exported.".to_owned())
    } else if detail.payment.status == "released"
        && detail
            .bank_account
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        Some(
            "Assign a bank ledger account before export. This payment has no bank account, so the server will refuse to export it."
                .to_owned(),
        )
    } else if detail.payment.status == "released" {
        Some(
            "Your role can view this payment but cannot export it. Exporting needs the finance.write permission on a company Finance assignment \u{2014} the server re-checks it and refuses branch- or department-scoped assignments."
                .to_owned(),
        )
    } else {
        Some(format!(
            "This payment is {} and cannot be exported. Only released payments can be exported.",
            detail.payment.status
        ))
    }
}

pub fn build_payment_export(detail: &PaymentDetail) -> Result<PaymentExportDraft, String> {
    if !can_export_payment(detail) {
        return Err(payment_export_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then export it again.".to_owned()));
    }
    let bank_account = detail
        .bank_account
        .as_deref()
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let ids = vec![detail.payment.id.trim().to_owned()];
    validate_payment_export(&ids)?;
    Ok(PaymentExportDraft {
        payment_id: detail.payment.id.clone(),
        ids,
        number: detail.payment.number.clone(),
        payment_date: detail.payment.payment_date.clone(),
        amount_minor: detail.payment.amount_minor,
        currency: detail.payment.currency.clone(),
        bank_account,
    })
}

pub fn payment_export_matches(
    exported: &ExportedPaymentFile,
    draft: &PaymentExportDraft,
) -> bool {
    exported.format == "csv"
        && exported.settlement_required
        && exported.rows == draft.ids.len() as i64
        && !exported.content.is_empty()
        && exported.content.len() <= 10 * 1024 * 1024
        && serde_json::to_string(&exported.content).is_ok_and(|encoded| {
            erpx_client::visit_download::verified(
                encoded.as_bytes(),
                encoded.len(),
                &exported.sha256,
            )
        })
}

pub fn payment_export_notice(exported: &ExportedPaymentFile, draft: &PaymentExportDraft) -> String {
    format!(
        "Released payment {} exported \u{2014} server confirms {} file ({} rows, SHA-256 {}). Settlement is still required: record the bank result separately before treating this payment as settled.",
        draft.number, exported.format, exported.rows, exported.sha256
    )
}

pub fn confirm_payment_export(
    exported: &ExportedPaymentFile,
    draft: &PaymentExportDraft,
    found: &PaymentDetail,
) -> Result<(), String> {
    if !payment_export_matches(exported, draft) {
        return Err("Confirmation mismatch: the exported file does not match this payment.".into());
    }
    if found.payment.id != draft.payment_id {
        return Err("Confirmation mismatch: the payment record is a different payment.".into());
    }
    if found.payment.status != "released" {
        return Err("Confirmation mismatch: the payment record is no longer released.".into());
    }
    if found.payment.number != draft.number || found.payment.payment_date != draft.payment_date {
        return Err("Confirmation mismatch: the payment number or date differs.".into());
    }
    if !found.payment.currency.eq_ignore_ascii_case(&draft.currency) {
        return Err("Confirmation mismatch: the payment record currency differs.".into());
    }
    if found.payment.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the payment record amount differs.".into());
    }
    if found.bank_account.as_deref().map(str::trim) != Some(draft.bank_account.as_str()) {
        return Err("Confirmation mismatch: the payment bank account differs.".into());
    }
    Ok(())
}

pub const PAYMENT_EXPORT_FILENAME: &str = "released-payments.csv";
pub const PAYMENT_EXPORT_UNAVAILABLE: &str =
    "The exported CSV cannot be saved on this connection. Copy the file content below instead.";

pub fn payment_export_download_supported() -> bool {
    cfg!(target_arch = "wasm32")
        || cfg!(all(not(target_arch = "wasm32"), target_os = "macos"))
}

pub fn payment_export_download_label() -> &'static str {
    if cfg!(all(not(target_arch = "wasm32"), target_os = "macos")) {
        "Save CSV to Downloads"
    } else {
        "Download CSV"
    }
}

pub fn payment_export_download_note(destination: &str) -> String {
    if destination.is_empty() {
        "Exported CSV downloaded.".to_owned()
    } else {
        format!("Exported CSV saved to {destination}.")
    }
}

pub fn payment_export_download_script(
    exported: &ExportedPaymentFile,
    draft: &PaymentExportDraft,
) -> Option<String> {
    if !payment_export_matches(exported, draft) {
        return None;
    }
    let text = serde_json::to_string(&exported.content).ok()?;
    let filename = serde_json::to_string(PAYMENT_EXPORT_FILENAME).ok()?;
    Some(format!(
        "(() => {{ const blob = new Blob([{text}], {{ type: \"text/csv;charset=utf-8\" }}); const url = URL.createObjectURL(blob); const anchor = document.createElement(\"a\"); anchor.href = url; anchor.download = {filename}; document.body.appendChild(anchor); anchor.click(); anchor.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000); }})();"
    ))
}

#[cfg(target_arch = "wasm32")]
fn save_payment_export(
    exported: &ExportedPaymentFile,
    draft: &PaymentExportDraft,
) -> Option<String> {
    let script = payment_export_download_script(exported, draft)?;
    document::eval(&script);
    Some(String::new())
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn save_payment_export(
    exported: &ExportedPaymentFile,
    draft: &PaymentExportDraft,
) -> Option<String> {
    if !payment_export_matches(exported, draft) {
        return None;
    }
    erpx_client::visit_download::save_bytes(
        PAYMENT_EXPORT_FILENAME,
        exported.content.as_bytes(),
    )
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
fn save_payment_export(
    _exported: &ExportedPaymentFile,
    _draft: &PaymentExportDraft,
) -> Option<String> {
    None
}

pub const PAY_KINDS: [(&str, &str); 2] = [("payment", "Payment"), ("receipt", "Receipt")];

pub fn payment_kind_label(kind: &str) -> String {
    PAY_KINDS
        .iter()
        .find(|(value, _)| *value == kind)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

pub fn payment_link_label(value: &Option<String>) -> String {
    value
        .clone()
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "None".to_owned())
}

pub fn payment_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this payment.".to_owned())
    }
}

pub fn pay_create_note(access: &Access) -> Option<String> {
    if access.can_write() {
        None
    } else {
        Some(
            "Your role can view payments but cannot create them. Creating a payment needs the finance.write permission."
                .to_owned(),
        )
    }
}

pub fn can_create_payment(access: &Access) -> bool {
    access.can_write()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentCreateDraft {
    pub input: PaymentCreateInput,
    pub kind_label: String,
    pub amount_minor: i64,
}

pub fn build_payment_create(
    access: &Access,
    kind: &str,
    payment_number: &str,
    payment_date: &str,
    currency: &str,
    amount: &str,
    party_id: &str,
    bank_account: &str,
    settlement_invoice_id: &str,
    correction_payment_id: &str,
) -> Result<PaymentCreateDraft, String> {
    if let Some(note) = pay_create_note(access) {
        return Err(note);
    }
    let optional = |text: &str| -> Option<String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    let input = PaymentCreateInput {
        party_id: optional(party_id),
        kind: kind.to_owned(),
        payment_number: payment_number.trim().to_owned(),
        payment_date: payment_date.trim().to_owned(),
        currency: currency.trim().to_uppercase(),
        amount: amount.trim().to_owned(),
        bank_account: optional(bank_account),
        settlement_invoice_id: optional(settlement_invoice_id),
        correction_payment_id: optional(correction_payment_id),
    };
    validate_payment_create(&input)?;
    let amount_minor = payment_create_amount_minor(&input.amount)
        .ok_or_else(|| "Enter the payment amount again.".to_owned())?;
    Ok(PaymentCreateDraft {
        kind_label: payment_kind_label(&input.kind),
        input,
        amount_minor,
    })
}

pub fn payment_create_notice(created: &CreatedPayment, draft: &PaymentCreateDraft) -> String {
    format!(
        "Payment {} created — server confirms status {} (version {}), amount {}.",
        draft.input.payment_number,
        created.status,
        created.version,
        money(draft.amount_minor, &draft.input.currency)
    )
}

pub fn confirm_payment_create(
    created: &CreatedPayment,
    draft: &PaymentCreateDraft,
    found: &PaymentPage,
) -> Result<(), String> {
    let Some(item) = found.items.iter().find(|item| item.id == created.id) else {
        return Err("Confirmation mismatch: the payment was not found on re-read.".into());
    };
    if item.status != created.status {
        return Err("Confirmation mismatch: the payment status differs.".into());
    }
    if item.number != draft.input.payment_number
        || item.kind != draft.input.kind
        || item.payment_date != draft.input.payment_date
    {
        return Err("Confirmation mismatch: the payment number, kind or date differs.".into());
    }
    if !item.currency.eq_ignore_ascii_case(&draft.input.currency) {
        return Err("Confirmation mismatch: the payment currency differs.".into());
    }
    if item.amount_minor != draft.amount_minor
        || item.outstanding_minor
            != payment_create_amount_minor(&created.outstanding).unwrap_or(-1)
    {
        return Err("Confirmation mismatch: the payment amount differs.".into());
    }
    if created.settlement_invoice_id != draft.input.settlement_invoice_id
        || created.correction_payment_id != draft.input.correction_payment_id
    {
        return Err("Confirmation mismatch: the payment links differ.".into());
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
pub(super) struct PayPort(pub(super) Arc<dyn FinancePort>);

impl PartialEq for PayPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaymentProofSelection {
    Journal,
    Bank,
}

enum PaymentProofRead {
    Journal(JournalDetail),
    Bank(BankTransaction),
}

#[component]
fn PaymentEvidenceView(
    port: PayPort,
    scope: String,
    detail: PaymentDetail,
    receipt: Option<crate::port::SettlementReceipt>,
) -> Element {
    let mut selection = use_signal(|| None::<PaymentProofSelection>);
    let reader = port.0.clone();
    let expected = scope.clone();
    let payment = detail.clone();
    let proof = receipt.clone();
    let mut evidence = use_resource(move || {
        let reader = reader.clone();
        let expected = expected.clone();
        let payment = payment.clone();
        let proof = proof.clone();
        async move {
            let target = (*selection.read())?;
            let stale = || {
                FinanceError::Unavailable(
                    "Evidence no longer matches this payment. Refresh the payment.".into(),
                )
            };
            if reader.invoice_post_scope().as_ref() != Some(&expected) {
                return Some((target, Err(stale())));
            }
            let result = match target {
                PaymentProofSelection::Journal => match payment.journal_id.as_deref() {
                    Some(id) => match reader.get_journal_detail(id).await {
                        Ok(Some(found)) if payment.settlement_journal(&found) => {
                            Ok(PaymentProofRead::Journal(found))
                        }
                        Ok(_) => Err(stale()),
                        Err(error) => Err(error),
                    },
                    None => Err(stale()),
                },
                PaymentProofSelection::Bank => {
                    match proof.filter(|p| p.applies(&payment, &expected)) {
                        Some(proof) => match reader.get_bank_match(proof.bank_id()).await {
                            Ok(found) if proof.matches_bank(&found) => {
                                Ok(PaymentProofRead::Bank(found.selected))
                            }
                            Ok(_) => Err(stale()),
                            Err(error) => Err(error),
                        },
                        None => Err(stale()),
                    }
                }
            };
            Some((
                target,
                if reader.invoice_post_scope().as_ref() == Some(&expected) {
                    result
                } else {
                    Err(stale())
                },
            ))
        }
    });
    if port.0.invoice_post_scope().as_ref() != Some(&scope) {
        return rsx! {};
    }
    let read = evidence.read();
    let selected = *selection.read();
    let visible = read
        .as_ref()
        .and_then(Option::as_ref)
        .filter(|(target, _)| Some(*target) == selected)
        .map(|(_, result)| result);
    rsx! {
        section { class: "fin-card", aria_label: "Settlement evidence",
            h3 { class: "fin-h2", "Settlement evidence" }
            button { r#type: "button", class: "fin-btn", onclick: move |_| selection.set(Some(PaymentProofSelection::Journal)), "View posted journal" }
            if let Some(proof) = receipt.as_ref().filter(|p| p.applies(&detail, &scope)) {
                button { r#type: "button", class: "fin-btn", onclick: move |_| selection.set(Some(PaymentProofSelection::Bank)), "View matched bank transaction " {proof.bank_id()} }
            }
            if selected.is_some() {
                button { r#type: "button", onclick: move |_| selection.set(None), "Close evidence" }
                match view(visible) {
                    View::Wait => rsx! { p { role: "status", "Loading evidence…" } },
                    View::Fail(error) => fail_block(error, Callback::new(move |_: ()| evidence.restart())),
                    View::Ready(PaymentProofRead::Journal(found)) => rsx! { JournalDetailView { detail: found.clone() } },
                    View::Ready(PaymentProofRead::Bank(found)) => bank_transaction_detail(found),
                }
            }
        }
    }
}

#[component]
fn PaymentSettlementView(
    port: PayPort,
    settlement: crate::port::PaymentSettlement,
    done: Callback<()>,
    confirmed: Callback<Option<crate::port::SettlementReceipt>>,
) -> Element {
    let mut bank = use_signal(String::new);
    let mut period = use_signal(String::new);
    let mut reference = use_signal(String::new);
    let mut proof = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut failed = use_signal(|| None::<FinanceError>);
    let mut journal = use_signal(|| None::<String>);
    let locked = *busy.read() || journal.read().is_some() || failed.read().is_some();
    let selected = bank.read().clone();
    let period_id = period.read().clone();
    let reference_text = reference.read().clone();
    let proof_text = proof.read().clone();
    let blocked = locked
        || settlement
            .request(&selected, &period_id, &reference_text, &proof_text)
            .is_err();
    let (amount, balance, currency) = settlement.amounts();
    let allocation = money(amount, currency);
    let remaining = money(balance, currency);
    let reviewed = settlement.clone();
    let submit = move |_| {
        if blocked || *busy.peek() || failed.peek().is_some() || journal.peek().is_some() {
            return;
        }
        busy.set(true);
        let writer = port.0.clone();
        let reviewed = reviewed.clone();
        let selected = selected.clone();
        let period_id = period_id.clone();
        let reference_text = reference_text.clone();
        let proof_text = proof_text.clone();
        spawn(async move {
            match writer
                .settle_payment(
                    &reviewed,
                    &selected,
                    &period_id,
                    &reference_text,
                    &proof_text,
                )
                .await
            {
                Ok(id) => {
                    confirmed.call(reviewed.receipt(&selected, &id));
                    journal.set(Some(id));
                    done.call(());
                }
                Err(problem) => failed.set(Some(problem)),
            }
            busy.set(false);
        });
    };
    rsx! {
        section { class: "fin-card", aria_label: "Settle payment",
            h3 { class: "fin-h2", "Settle against invoice {settlement.number}" }
            p { "Allocate {allocation} to invoice {settlement.number}. Estimated invoice balance after payment is {remaining}." }
            if settlement.banks.is_empty() || settlement.periods.is_empty() {
                p { class: "fin-muted", "An eligible bank transaction and an open accounting period are required." }
            } else {
                label { class: "fin-label", "Bank transaction"
                    select { value: "{bank}", disabled: locked, onchange: move |e| bank.set(e.value()),
                        option { value: "", "Choose bank evidence" }
                        for item in &settlement.banks {
                            option { key: "{item.id}", value: "{item.id}",
                                "{item.transaction_date} · {item.statement_number} · {item.external_id} · "
                                {money(item.amount_minor, &item.currency)}
                            }
                        }
                    }
                }
                label { class: "fin-label", "Open period covering the bank date"
                    select { value: "{period}", disabled: locked, onchange: move |e| period.set(e.value()),
                        option { value: "", "Choose an open period" }
                        for item in &settlement.periods {
                            option { key: "{item.id}", value: "{item.id}", "{item.name} · {item.start_date} – {item.end_date}" }
                        }
                    }
                }
                label { class: "fin-label", "Bank reference"
                    input { value: "{reference}", disabled: locked, maxlength: "160", oninput: move |e| reference.set(e.value()) }
                }
                label { class: "fin-label", "Payment proof"
                    textarea { value: "{proof}", disabled: locked, maxlength: "1000", oninput: move |e| proof.set(e.value()) }
                }
                button { r#type: "button", class: "fin-btn", disabled: blocked, onclick: submit, "Confirm full allocation and post journal" }
                if let Some(problem) = failed.read().as_ref() {
                    p { class: "fin-error", role: "alert", "{problem}. Check the payment and journal before trying again." }
                    button { r#type: "button", disabled: *busy.read(), onclick: move |_| done.call(()), "Reload payment" }
                }
                if let Some(id) = journal.read().as_ref() {
                    p { role: "status", "Verified settlement with journal {id}." }
                }
            }
        }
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

pub fn pay_allocate_basis(detail: &PaymentDetail) -> Option<i64> {
    if !matches!(detail.payment.status.as_str(), "released" | "settled")
        || detail.payment.outstanding_minor <= 0
        || detail.version < 1
        || detail
            .journal_id
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        return None;
    }
    Some(detail.version)
}

pub fn can_allocate_payment(detail: &PaymentDetail) -> bool {
    pay_allocate_basis(detail).is_some() && detail.access.read && detail.access.can_write()
}

pub fn pay_allocate_note(detail: &PaymentDetail) -> Option<String> {
    if can_allocate_payment(detail) {
        return None;
    }
    if pay_allocate_basis(detail).is_some() {
        return Some(
            "Your role can view this payment but cannot allocate it. Allocating needs the finance.write permission."
                .to_owned(),
        );
    }
    match detail.payment.status.as_str() {
        "draft" | "in_review" | "approved" => Some(
            "Confirm the bank evidence before allocating this payment to an open invoice."
                .to_owned(),
        ),
        "voided" => Some("This payment was voided and cannot be allocated.".to_owned()),
        _ if detail.payment.outstanding_minor <= 0 => {
            Some("This payment has no outstanding balance left to allocate.".to_owned())
        }
        _ => Some(
            "A posted payment journal is required before this payment can be allocated."
                .to_owned(),
        ),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPaymentAllocate {
    pub payment_id: String,
    pub number: String,
    pub invoice_id: String,
    pub amount: String,
    pub amount_minor: i64,
    pub currency: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn build_payment_allocate(
    detail: &PaymentDetail,
    invoice_id: &str,
    amount: &str,
) -> Result<PreparedPaymentAllocate, String> {
    if !can_allocate_payment(detail) {
        return Err(pay_allocate_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then allocate it again.".to_owned()));
    }
    let version = pay_allocate_basis(detail)
        .ok_or_else(|| "Refresh the payment, then allocate it again.".to_owned())?;
    validate_payment_allocate(invoice_id, amount, version)?;
    let amount_minor = payment_create_amount_minor(amount).ok_or_else(|| {
        "Enter an allocation amount greater than zero, with at most two decimal places."
            .to_owned()
    })?;
    if amount_minor > detail.payment.outstanding_minor {
        return Err("Allocation exceeds the outstanding payment balance.".to_owned());
    }
    Ok(PreparedPaymentAllocate {
        payment_id: detail.payment.id.clone(),
        number: detail.payment.number.clone(),
        invoice_id: invoice_id.trim().to_owned(),
        amount: amount.trim().to_owned(),
        amount_minor,
        currency: detail.payment.currency.clone(),
        expected_version: version,
        key: String::new(),
    })
}

pub fn confirm_payment_allocate(
    allocated: &AllocatedPayment,
    before: &PaymentDetail,
    after: &PaymentDetail,
) -> Result<(), String> {
    if allocated.payment_id != before.payment.id || after.payment.id != before.payment.id {
        return Err(
            "Confirmation mismatch: the allocation belongs to a different payment.".to_owned(),
        );
    }
    if after.version != before.version.checked_add(1).unwrap_or(i64::MIN) {
        return Err(
            "Confirmation mismatch: the payment version did not advance by one.".to_owned(),
        );
    }
    if !after.access.read
        || before.payment.currency != after.payment.currency
        || before.payment.kind != after.payment.kind
        || before.payment.amount_minor != after.payment.amount_minor
        || before.party_id != after.party_id
        || before.journal_id != after.journal_id
        || allocated.allocated_minor <= 0
        || after.payment.outstanding_minor < 0
        || before.payment.outstanding_minor.checked_sub(allocated.allocated_minor)
            != Some(after.payment.outstanding_minor)
    {
        return Err("The refreshed payment balance does not match this allocation.".to_owned());
    }
    if !after.allocations.iter().any(|row| {
        row.invoice_id == allocated.invoice_id
            && row.amount_minor == allocated.allocated_minor
            && !before.allocations.iter().any(|prior| prior.id == row.id)
    }) {
        return Err(
            "Confirmation mismatch: the refreshed payment does not show this allocation."
                .to_owned(),
        );
    }
    Ok(())
}

pub fn payment_allocate_notice(
    allocated: &AllocatedPayment,
    before: &PaymentDetail,
    after: &PaymentDetail,
) -> Result<String, String> {
    confirm_payment_allocate(allocated, before, after)?;
    Ok(format!(
        "Payment {} allocated {} to invoice {}. Remaining payment balance {} (version {}).",
        before.payment.number,
        money(allocated.allocated_minor, &before.payment.currency),
        allocated.invoice_id,
        money(after.payment.outstanding_minor, &after.payment.currency),
        after.version
    ))
}

pub fn pay_reverse_basis(detail: &PaymentDetail) -> Option<i64> {
    if !detail.access.read
        || detail.payment.status != "settled"
        || detail.payment.id.trim().is_empty()
        || detail
            .journal_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
        || detail.allocations.is_empty()
        || !(1..=9_007_199_254_740_990).contains(&detail.version)
    {
        return None;
    }
    Some(detail.version)
}

fn pay_reverse_same_creator(detail: &PaymentDetail) -> bool {
    detail.current_user_id.as_deref().is_some_and(|actor| {
        !actor.trim().is_empty()
            && !detail.created_by.trim().is_empty()
            && actor == detail.created_by
    })
}

pub fn can_reverse_payment(detail: &PaymentDetail) -> bool {
    pay_reverse_basis(detail).is_some()
        && detail.access.can_write()
        && detail.access.can_approve()
        && !pay_reverse_same_creator(detail)
}

pub fn pay_reverse_note(detail: &PaymentDetail) -> Option<String> {
    if can_reverse_payment(detail) {
        return None;
    }
    if pay_reverse_basis(detail).is_none() {
        return None;
    }
    if pay_reverse_same_creator(detail) {
        return Some(
            "You prepared this payment, so an independent finance approver must reverse it."
                .to_owned(),
        );
    }
    Some(
        "Your role can view this payment but cannot reverse it. Reversing needs the finance.write and finance.approve permissions."
            .to_owned(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedPaymentReverse {
    pub payment_id: String,
    pub number: String,
    pub period_id: String,
    pub entry_date: String,
    pub reason: String,
    pub expected_version: i64,
}

pub fn build_payment_reverse(
    detail: &PaymentDetail,
    period_id: &str,
    entry_date: &str,
    reason: &str,
) -> Result<PreparedPaymentReverse, String> {
    if !can_reverse_payment(detail) {
        return Err(pay_reverse_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then reverse it again.".to_owned()));
    }
    let version = pay_reverse_basis(detail)
        .ok_or_else(|| "Refresh the payment, then reverse it again.".to_owned())?;
    validate_payment_reverse(period_id, entry_date, reason, version)?;
    Ok(PreparedPaymentReverse {
        payment_id: detail.payment.id.clone(),
        number: detail.payment.number.clone(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        reason: reason.trim().to_owned(),
        expected_version: version,
    })
}

pub fn confirm_payment_reverse(
    reversed: &ReversedPayment,
    before: &PaymentDetail,
    after: &PaymentDetail,
) -> Result<(), String> {
    if reversed.id != before.payment.id || after.payment.id != before.payment.id {
        return Err(
            "Confirmation mismatch: the reversal belongs to a different payment.".to_owned(),
        );
    }
    if reversed.status != "voided" || after.payment.status != "voided" {
        return Err("Confirmation mismatch: the payment record is not voided.".to_owned());
    }
    let wanted = before.version.checked_add(1).unwrap_or(i64::MIN);
    if reversed.version != wanted || after.version != wanted {
        return Err(
            "Confirmation mismatch: the payment version did not advance by one.".to_owned(),
        );
    }
    if reversed.reversal_journal_id.trim().is_empty()
        || before.journal_id.as_deref() == Some(reversed.reversal_journal_id.as_str())
    {
        return Err("Confirmation mismatch: the reversal journal is missing.".to_owned());
    }
    if before.payment.currency != after.payment.currency
        || before.payment.kind != after.payment.kind
        || before.payment.amount_minor != after.payment.amount_minor
        || before.party_id != after.party_id
        || before.journal_id != after.journal_id
        || before.created_by != after.created_by
    {
        return Err("The refreshed payment does not match this reversal.".to_owned());
    }
    Ok(())
}

pub fn payment_reverse_notice(
    reversed: &ReversedPayment,
    before: &PaymentDetail,
    after: &PaymentDetail,
) -> Result<String, String> {
    confirm_payment_reverse(reversed, before, after)?;
    let restored = if reversed.restored_allocations > 0 {
        format!(" {} allocated invoice(s) restored.", reversed.restored_allocations)
    } else {
        String::new()
    };
    Ok(format!(
        "Payment {} reversed \u{2014} server confirms status {} (version {}), reversal journal {}.{}",
        before.payment.number, reversed.status, reversed.version, reversed.reversal_journal_id, restored
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentAllocateAttempt {
    key: String,
    input: PreparedPaymentAllocate,
}

#[derive(Clone)]
pub(super) struct PaymentAllocateReceipt {
    pub(super) allocated: AllocatedPayment,
    pub(super) input: PreparedPaymentAllocate,
    pub(super) before: PaymentDetail,
}

impl PaymentAllocateReceipt {
    pub(super) fn notice(&self, after: &PaymentDetail) -> Result<String, String> {
        let id = format!("allocation-{}", self.input.key);
        if self.input.key.is_empty()
            || self.allocated.payment_id != self.input.payment_id
            || self.allocated.invoice_id != self.input.invoice_id
            || self.allocated.allocated_minor != self.input.amount_minor
            || self.before.version != self.input.expected_version
            || self.before.payment.currency != self.input.currency
            || self.before.allocations.iter().any(|row| row.id == id)
            || !after.allocations.iter().any(|row| {
                row.id == id
                    && row.invoice_id == self.input.invoice_id
                    && row.amount_minor == self.input.amount_minor
            })
        {
            return Err("The refreshed payment is missing the submitted allocation reference.".into());
        }
        payment_allocate_notice(&self.allocated, &self.before, after)
    }
}

fn held_payment_allocate_uncertain(
    held: Option<&PreparedPaymentAllocate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_payment_allocate_line(held: &PreparedPaymentAllocate) -> String {
    format!(
        "Result unknown: this allocation to invoice {} may already have applied. Try again resends exactly this allocation under the same reference, so it cannot allocate twice. Terms are locked until this resolves — reload the payment to see whether it landed before changing anything.",
        held.invoice_id
    )
}

#[component]
fn PaymentAllocateView(port: PayPort, detail: PaymentDetail, scope: String, done: Callback<()>) -> Element {
    if can_allocate_payment(&detail) {
        rsx! { PaymentAllocateForm { port, detail, scope, done } }
    } else if let Some(note) = pay_allocate_note(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "{note}" }
            }
        }
    } else {
        rsx! {}
    }
}

#[component]
fn PaymentAllocateForm(
    port: PayPort,
    detail: PaymentDetail,
    scope: String,
    done: Callback<()>,
) -> Element {
    let port = port.0;
    let payment_number = detail.payment.number.clone();
    let outstanding_text = money(detail.payment.outstanding_minor, &detail.payment.currency);
    let version = detail.version;
    let before_detail = detail.clone();
    let mut invoice_in = use_signal(String::new);
    let mut amount_in = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPaymentAllocate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PaymentAllocateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PaymentAllocateReceipt>);
    let write_scope = scope.clone();
    let decide_port = port.clone();
    let decide_res = use_resource(move || {
        let p = decide_port.clone();
        let expected = write_scope.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let stale = || FinanceError::Unavailable("Payment scope changed. Reload the record.".into());
                    if p.invoice_post_scope().as_ref() != Some(&expected) {
                        return Some((a.key, Err(stale())));
                    }
                    let result = p.allocate_payment(
                        &a.input.payment_id,
                        &a.input.invoice_id,
                        &a.input.amount,
                        a.input.expected_version,
                        &a.key,
                    ).await;
                    let result = if p.invoice_post_scope().as_ref() == Some(&expected) {
                        result
                    } else {
                        Err(stale())
                    };
                    Some((a.key, result))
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
            Ok(allocated) => {
                latched_uncertain.set(false);
                receipt.set(Some(PaymentAllocateReceipt {
                    allocated,
                    input: current.input.clone(),
                    before: before_detail.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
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
        let expected = scope.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => {
                    let stale = || FinanceError::Unavailable("Payment scope changed. Reload the record.".into());
                    if p.invoice_post_scope().as_ref() != Some(&expected) {
                        return Some(Err(stale()));
                    }
                    let result = p.get_payment_detail(&found.allocated.payment_id).await;
                    Some(if p.invoice_post_scope().as_ref() == Some(&expected) {
                        result
                    } else {
                        Err(stale())
                    })
                }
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
        if *latched_uncertain.peek() || held_payment_allocate_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_payment_allocate_line(held_item)));
            }
            return;
        }
        match build_payment_allocate(
            &detail_prepare,
            &invoice_in.read().clone(),
            &amount_in.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(mut input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| payment_allocate_key(&nonce))
                {
                    Some(key) => {
                        input.key = key;
                        prepared.set(Some(input));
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
        attempt.set(Some(PaymentAllocateAttempt {
            key: current.key.clone(),
            input: current,
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let refresh_cb = Callback::new(move |_: ()| {
        if *latched_uncertain.peek() || attempt.peek().is_some() {
            return;
        }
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
    let invoice_now = invoice_in.read().clone();
    let amount_now = amount_in.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_payment_allocate_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Allocate this payment" }
            p { class: "fin-muted", "Allocating payment {payment_number} (version {version}, outstanding {outstanding_text}) applies part or all of its outstanding balance to one open invoice for the same party and currency. It requires finance.write — the server checks the payment version, open invoice, party, currency and balances." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "Check the refreshed payment record below before continuing." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-payment-allocate-invoice", "Open invoice" }
                input {
                    id: "fin-payment-allocate-invoice",
                    class: "fin-input",
                    value: "{invoice_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        invoice_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-payment-allocate-amount", "Allocation amount" }
                input {
                    id: "fin-payment-allocate-amount",
                    class: "fin-input",
                    value: "{amount_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        amount_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare allocation"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending allocation request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared allocation" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Payment" } dd { "{current.number}" } }
                            div { class: "fin-field", dt { "Invoice" } dd { "{current.invoice_id}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.amount_minor, &current.currency)}" } }
                            div { class: "fin-field", dt { "Current version" } dd { "{current.expected_version}" } }
                        }
                        p { class: "fin-muted", "Allocating uses the secure reference held for this prepared allocation. Editing the invoice or amount discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Sending…" } else { "Allocate payment" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy || uncertain,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh payment"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_payment_allocate_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this allocation, so the payment and invoice are unchanged. Try again resends exactly this allocation under the same reference; editing the invoice or amount discards it." }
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
                                            disabled: busy || uncertain,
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
                    p { class: "fin-void-title", "Allocation receipt" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Number" } dd { "{payment_number}" } }
                        div { class: "fin-field", dt { "Invoice" } dd { "{current_receipt.allocated.invoice_id}" } }
                        div { class: "fin-field", dt { "Allocated" } dd { "{money(current_receipt.allocated.allocated_minor, &current_receipt.input.currency)}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the payment record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The server returned a receipt, but the payment record could not be re-read ({error_line(error)}). Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The server returned a receipt, but the payment could not be found on re-read. Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match current_receipt.notice(found) {
                            Ok(notice) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "{notice}" }
                                {payment_detail(found)}
                                button { class: "fin-btn", onclick: move |_| done.call(()), "Return to payment" }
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

#[component]
fn PaymentReverseView(
    port: PayPort,
    detail: PaymentDetail,
    scope: String,
    done: Callback<()>,
) -> Element {
    if can_reverse_payment(&detail) {
        rsx! { PaymentReverseForm { port, detail, scope, done } }
    } else if let Some(note) = pay_reverse_note(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "{note}" }
            }
        }
    } else {
        rsx! {}
    }
}

#[component]
fn PaymentReverseForm(
    port: PayPort,
    detail: PaymentDetail,
    scope: String,
    done: Callback<()>,
) -> Element {
    let mut period = use_signal(String::new);
    let mut date = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<FinanceError>);
    let mut receipt = use_signal(|| None::<ReversedPayment>);
    let mut verified_notice = use_signal(|| None::<String>);
    let mut verify_error = use_signal(|| None::<String>);
    let reader = port.0.clone();
    let mut periods = use_resource(move || {
        let reader = reader.clone();
        async move { reader.list_periods().await }
    });
    let ready = periods.read().clone();
    let Some(ready) = ready else {
        return rsx! {p { class: "fin-muted", "Loading open periods\u{2026}" }};
    };
    let entries = match ready {
        Ok(entries) => entries,
        Err(e) => return fail_block(&e, Callback::new(move |_: ()| periods.restart())),
    };
    let selected = period.read().clone();
    let entry = date.read().clone();
    let reason_now = reason.read().clone();
    let held_receipt = receipt.read().clone();
    let blocked = *busy.read()
        || held_receipt.is_some()
        || !entries
            .iter()
            .any(|p| p.id == selected && p.state == "open")
        || !valid_date(&entry)
        || period_date_block(&entries, &selected, &entry).is_some()
        || !(3..=500).contains(&reason_now.trim().chars().count());
    let locked = *busy.read()
        || held_receipt.is_some()
        || matches!(error.read().as_ref(), Some(FinanceError::Unavailable(_)));
    let reviewed = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if blocked || *busy.peek() || receipt.peek().is_some() {
            return;
        }
        let prepared = match build_payment_reverse(&reviewed, &selected, &entry, &reason_now) {
            Ok(prepared) => prepared,
            Err(message) => {
                error.set(Some(FinanceError::Invalid(message)));
                return;
            }
        };
        let Some(key) = payment_reverse_command_key(
            &scope,
            &prepared.payment_id,
            &prepared.period_id,
            &prepared.entry_date,
            &prepared.reason,
            prepared.expected_version,
        ) else {
            error.set(Some(FinanceError::Unavailable(
                "A secure reference is unavailable \u{2014} reload the page, then try again.".into(),
            )));
            return;
        };
        let writer = port.0.clone();
        let payment_id = prepared.payment_id.clone();
        let expected_scope = scope.clone();
        let before = reviewed.clone();
        busy.set(true);
        error.set(None);
        verify_error.set(None);
        verified_notice.set(None);
        spawn(async move {
            match writer
                .reverse_payment(
                    &payment_id,
                    &prepared.period_id,
                    &prepared.entry_date,
                    &prepared.reason,
                    prepared.expected_version,
                    &key,
                )
                .await
            {
                Ok(reversed) => {
                    match scoped_payment_workspace(writer.as_ref(), &payment_id).await {
                        Ok(Some((found, found_scope)))
                            if found_scope.as_deref() == Some(expected_scope.as_str()) =>
                        {
                            match payment_reverse_notice(&reversed, &before, &found.detail) {
                                Ok(notice) => {
                                    verified_notice.set(Some(notice));
                                    receipt.set(Some(reversed));
                                }
                                Err(message) => {
                                    verify_error.set(Some(message));
                                    receipt.set(Some(reversed));
                                }
                            }
                        }
                        Ok(_) => {
                            verify_error.set(Some(
                                "The selected company or role changed. Reload this payment to confirm the reversal."
                                    .to_owned(),
                            ));
                            receipt.set(Some(reversed));
                        }
                        Err(problem) => {
                            verify_error.set(Some(format!(
                                "Reversed, but the refreshed payment could not be confirmed: {problem}. Reload this payment to check it."
                            )));
                            receipt.set(Some(reversed));
                        }
                    }
                }
                Err(problem) => error.set(Some(problem)),
            }
            busy.set(false);
        });
    });
    let number = detail.payment.number.clone();
    let allocations_count = detail.allocations.len();
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Correct posted payment" }
            p { class: "fin-muted",
                "Reverse this settled payment {number} and its {allocations_count} allocation(s). Reversing restores every allocated invoice, posts a balanced reversal journal with the original lines swapped, unmatches any matched bank row and voids the payment. It requires finance.write and finance.approve from an independent approver who is not the payment creator \u{2014} the server re-checks the payment version, posted journal and open period, and refuses if anything changed since this payment was loaded."
            }
            label { class: "fin-label", r#for: "fin-payment-reverse-period", "Open period"
                select {
                    id: "fin-payment-reverse-period",
                    value: "{period}",
                    disabled: locked,
                    onchange: move |event| period.set(event.value()),
                    option { value: "", "Choose a period" }
                    for p in entries.iter().filter(|p| p.state == "open") {
                        option { key: "{p.id}", value: "{p.id}", "{p.name} \u{00b7} {p.start_date} \u{2013} {p.end_date}" }
                    }
                }
            }
            label { class: "fin-label", r#for: "fin-payment-reverse-date", "Entry date"
                input {
                    id: "fin-payment-reverse-date",
                    r#type: "date",
                    value: "{date}",
                    disabled: locked,
                    oninput: move |event| date.set(event.value()),
                }
            }
            label { class: "fin-label", r#for: "fin-payment-reverse-reason", "Reason"
                input {
                    id: "fin-payment-reverse-reason",
                    class: "fin-input",
                    value: "{reason}",
                    disabled: locked,
                    oninput: move |event| reason.set(event.value()),
                }
            }
            if let Some(block) = period_date_block(&entries, &period.read(), &date.read()) {
                p { class: "fin-error", role: "alert", "{block}" }
            }
            if let Some(problem) = error.read().as_ref() {
                p { class: "fin-error", role: "alert", "{problem}" }
                div { class: "fin-void-actions",
                    if matches!(problem, FinanceError::Unavailable(_)) {
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: *busy.read(),
                            onclick: move |_| submit.call(()),
                            "Retry unchanged reversal"
                        }
                    }
                    button {
                        class: "fin-btn fin-btn-ghost",
                        disabled: *busy.read(),
                        onclick: move |_| done.call(()),
                        "Reload payment"
                    }
                }
            }
            if held_receipt.is_some() {
                if let Some(notice) = verified_notice.read().as_ref() {
                    p { class: "fin-balance-ok", role: "status", "{notice}" }
                    button {
                        class: "fin-btn fin-btn-ghost",
                        onclick: move |_| done.call(()),
                        "Refresh payment"
                    }
                }
                if let Some(problem) = verify_error.read().as_ref() {
                    p { class: "fin-error", role: "alert", "{problem}" }
                    button {
                        class: "fin-btn fin-btn-ghost",
                        onclick: move |_| done.call(()),
                        "Reload payment"
                    }
                }
                if verified_notice.read().is_none() && verify_error.read().is_none() {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the payment record\u{2026}" }
                }
            }
            button {
                class: "fin-btn",
                disabled: blocked || locked,
                onclick: move |_| submit.call(()),
                if *busy.read() { "Reversing\u{2026}" } else { "Reverse payment and allocations" }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SalesReceiptIssueDraft {
    pub payment_id: String,
    pub number: String,
    pub amount_minor: i64,
    pub currency: String,
}

pub fn can_issue_sales_receipt(detail: &PaymentDetail) -> bool {
    detail.payment.kind == "receipt"
        && detail.payment.status == "settled"
        && detail
            .journal_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
        && detail.access.read
        && detail.access.can_write()
}

pub fn sales_receipt_issue_note(detail: &PaymentDetail) -> Option<String> {
    if can_issue_sales_receipt(detail) {
        None
    } else if detail.payment.kind != "receipt" {
        Some("Only a customer receipt payment can be issued a customer receipt here.".to_owned())
    } else if detail.payment.status != "settled" {
        Some(format!(
            "Only a settled customer receipt can be issued a customer receipt. This payment is {}.",
            detail.payment.status
        ))
    } else if detail
        .journal_id
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        Some(
            "This receipt has no posted journal recorded, so the server will refuse to issue a customer receipt for it."
                .to_owned(),
        )
    } else {
        Some(
            "Your role can view this payment but cannot issue a customer receipt for it. Issuing needs the finance.write permission and a company Finance assignment — the server re-checks both."
                .to_owned(),
        )
    }
}

pub fn build_sales_receipt_issue(
    detail: &PaymentDetail,
) -> Result<SalesReceiptIssueDraft, String> {
    if !can_issue_sales_receipt(detail) {
        return Err(sales_receipt_issue_note(detail)
            .unwrap_or_else(|| "Refresh the payment, then issue the receipt again.".to_owned()));
    }
    Ok(SalesReceiptIssueDraft {
        payment_id: detail.payment.id.clone(),
        number: detail.payment.number.clone(),
        amount_minor: detail.payment.amount_minor,
        currency: detail.payment.currency.clone(),
    })
}

pub fn sales_receipt_issue_notice(
    issued: &IssuedSalesReceipt,
    draft: &SalesReceiptIssueDraft,
) -> String {
    format!(
        "Customer receipt {} issued for payment {} ({}). The issued copy is immutable — open the receipt record to view or export it.",
        issued.id,
        draft.number,
        money(draft.amount_minor, &draft.currency)
    )
}

pub fn confirm_sales_receipt_issue(
    issued: &IssuedSalesReceipt,
    draft: &SalesReceiptIssueDraft,
    found: &SalesReceiptDetail,
) -> Result<(), String> {
    if found.id != issued.id {
        return Err("Confirmation mismatch: the issued receipt is a different receipt.".into());
    }
    if found.payment_id != draft.payment_id {
        return Err("Confirmation mismatch: the issued receipt is for a different payment.".into());
    }
    if found.amount_minor != draft.amount_minor {
        return Err("Confirmation mismatch: the issued receipt amount differs.".into());
    }
    if !found.currency.eq_ignore_ascii_case(&draft.currency) {
        return Err("Confirmation mismatch: the issued receipt currency differs.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PreparedSalesReceiptIssue {
    pub(super) input: SalesReceiptIssueDraft,
    pub(super) key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SalesReceiptIssueAttempt {
    pub(super) key: String,
    pub(super) input: SalesReceiptIssueDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SalesReceiptIssueReceipt {
    pub(super) issued: IssuedSalesReceipt,
    pub(super) input: SalesReceiptIssueDraft,
}

pub(super) fn held_sales_receipt_issue_uncertain(
    held: Option<&PreparedSalesReceiptIssue>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

pub(super) fn uncertain_sales_receipt_issue_line(held: &PreparedSalesReceiptIssue) -> String {
    format!(
        "Result unknown: this receipt may already have been issued for payment {}. Try again resends exactly this issue request under the same reference, so it cannot issue twice — the server returns the existing receipt for this payment. Terms are locked until this resolves — reopen this payment, or reload, to see whether it landed before changing anything.",
        held.input.number
    )
}

#[component]
fn SalesReceiptIssueView(port: PayPort, detail: PaymentDetail, done: Callback<()>) -> Element {
    if can_issue_sales_receipt(&detail) {
        SalesReceiptIssueForm(port.0, detail, done)
    } else if detail.payment.kind == "receipt" {
        match sales_receipt_issue_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        rsx! {}
    }
}

#[allow(non_snake_case)]
fn SalesReceiptIssueForm(
    port: Arc<dyn FinancePort>,
    detail: PaymentDetail,
    done: Callback<()>,
) -> Element {
    let payment_number = detail.payment.number.clone();
    let amount_text = money(detail.payment.amount_minor, &detail.payment.currency);
    let mut prepared = use_signal(|| None::<PreparedSalesReceiptIssue>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<SalesReceiptIssueAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<SalesReceiptIssueReceipt>);
    let issue_port = port.clone();
    let issue_res = use_resource(move || {
        let p = issue_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.issue_sales_receipt(&a.input.payment_id, &a.key).await,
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
        let outcome = (*issue_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(issued) => {
                latched_uncertain.set(false);
                receipt.set(Some(SalesReceiptIssueReceipt {
                    issued,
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
                Some(found) => Some(p.get_sales_receipt(&found.issued.id).await),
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
        if held_sales_receipt_issue_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_sales_receipt_issue_line(held_item)));
            }
            return;
        }
        match build_sales_receipt_issue(&detail_prepare) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce()
                    .and_then(|nonce| sales_receipt_issue_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedSalesReceiptIssue { input, key }));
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
        attempt.set(Some(SalesReceiptIssueAttempt {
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
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_sales_receipt_issue_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Issue customer receipt" }
            p { class: "fin-muted", "Issuing freezes an immutable customer receipt for settled payment {payment_number} (amount {amount_text}). It needs finance.write and a company Finance assignment — the server re-checks the settled status and posted journal, and refuses if either changed. Issuing again returns the existing receipt instead of a second copy." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This receipt was issued below." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare customer receipt"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending issue request…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared customer receipt" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Payment" } dd { "{current.input.number}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                        }
                        p { class: "fin-muted", "Issuing uses the secure reference held for this prepared request. Going back discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Issuing…" } else { "Issue customer receipt" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Back" }
                            button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh payment" }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_sales_receipt_issue_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this issue request, so no receipt was issued. Try again resends exactly this request under the same reference; going back discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh payment" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Customer receipt issued" }
                    p { class: "fin-balance-ok", role: "status", "{sales_receipt_issue_notice(&current_receipt.issued, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Receipt" } dd { "{current_receipt.issued.id}" } }
                        div { class: "fin-field", dt { "Payment" } dd { "{current_receipt.input.number}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the receipt record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The receipt was issued, but the receipt record could not be re-read ({error_line(error)}). Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The receipt was issued, but it could not be found on re-read. Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_sales_receipt_issue(&current_receipt.issued, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the receipt record matches the issued receipt." }
                                dl { class: "fin-fields",
                                    div { class: "fin-field", dt { "Document" } dd { "{found.document_number}" } }
                                    div { class: "fin-field", dt { "Status" } dd { "{found.status}" } }
                                    div { class: "fin-field", dt { "SHA256" } dd { "{found.sha256}" } }
                                }
                                for allocation in found.allocations.clone() {
                                    p { class: "fin-muted", key: "{allocation.invoice_id}", "{sales_receipt_allocation_line(&allocation, &found.currency)}" }
                                }
                                if let Some(line) = sales_receipt_unapplied_line(&found) {
                                    p { class: "fin-muted", "{line}" }
                                }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPaymentExport {
    input: PaymentExportDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentExportAttempt {
    key: String,
    input: PaymentExportDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentExportReceipt {
    exported: ExportedPaymentFile,
    input: PaymentExportDraft,
}

fn held_payment_export_uncertain(
    held: Option<&PreparedPaymentExport>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_payment_export_line(held: &PreparedPaymentExport) -> String {
    format!(
        "Result unknown: this payment file may already have been exported (amount {}). Try again resends exactly this export under the same reference, so the bank file cannot be generated twice. Terms are locked until this resolves \u{2014} check the payment record, or reload, to see whether it landed before changing anything.",
        money(held.input.amount_minor, &held.input.currency)
    )
}

#[component]
fn PaymentExportView(
    port: PayPort,
    detail: PaymentDetail,
    scope: String,
    done: Callback<()>,
) -> Element {
    if can_export_payment(&detail) {
        PaymentExportForm(port.0, detail, scope, done)
    } else if detail.payment.status == "released" {
        match payment_export_note(&detail) {
            Some(note) => rsx! {
                div { class: "fin-void",
                    p { class: "fin-muted", "{note}" }
                }
            },
            None => rsx! {},
        }
    } else {
        rsx! {}
    }
}

#[allow(non_snake_case)]
fn PaymentExportForm(
    port: Arc<dyn FinancePort>,
    detail: PaymentDetail,
    scope: String,
    done: Callback<()>,
) -> Element {
    let payment_number = detail.payment.number.clone();
    let amount_text = money(detail.payment.amount_minor, &detail.payment.currency);
    let payment_date = detail.payment.payment_date.clone();
    let bank = detail
        .bank_account
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let mut prepared = use_signal(|| None::<PreparedPaymentExport>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PaymentExportAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PaymentExportReceipt>);
    let mut saved = use_signal(|| None::<String>);
    let write_scope = scope.clone();
    let export_port = port.clone();
    let export_res = use_resource(move || {
        let p = export_port.clone();
        let expected = write_scope.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => {
                    let stale = || {
                        FinanceError::Unavailable("Payment scope changed. Reload the record.".into())
                    };
                    if p.invoice_post_scope().as_ref() != Some(&expected) {
                        return Some((a.key, Err(stale())));
                    }
                    let result = p.export_payment_file(&a.input.ids, &a.key).await;
                    let result = if p.invoice_post_scope().as_ref() == Some(&expected) {
                        result
                    } else {
                        Err(stale())
                    };
                    Some((a.key, result))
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
        let outcome = (*export_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(exported) => {
                latched_uncertain.set(false);
                receipt.set(Some(PaymentExportReceipt {
                    exported,
                    input: current.input.clone(),
                }));
                failed.set(None);
                prep_error.set(None);
                saved.set(None);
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
    let receipt_scope = scope.clone();
    let receipt_res = use_resource(move || {
        let p = receipt_port.clone();
        let expected = receipt_scope.clone();
        async move {
            match receipt_sig.read().clone() {
                Some(found) => {
                    let stale = || {
                        FinanceError::Unavailable("Payment scope changed. Reload the record.".into())
                    };
                    if p.invoice_post_scope().as_ref() != Some(&expected) {
                        return Some(Err(stale()));
                    }
                    let result = p.get_payment_detail(&found.input.payment_id).await;
                    Some(if p.invoice_post_scope().as_ref() == Some(&expected) {
                        result
                    } else {
                        Err(stale())
                    })
                }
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
        if held_payment_export_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_payment_export_line(held_item)));
            }
            return;
        }
        match build_payment_export(&detail_prepare) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| payment_export_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPaymentExport { input, key }));
                        prep_error.set(None);
                        failed.set(None);
                    }
                    None => {
                        prep_error.set(Some(
                            "A secure reference is unavailable \u{2014} reload the page, then try again."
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
        attempt.set(Some(PaymentExportAttempt {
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
        saved.set(None);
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
    let save_cb = Callback::new(move |_: ()| {
        let Some(current) = receipt.read().clone() else {
            return;
        };
        if !payment_export_matches(&current.exported, &current.input) {
            saved.set(Some(PAYMENT_EXPORT_UNAVAILABLE.to_owned()));
            return;
        }
        match save_payment_export(&current.exported, &current.input) {
            Some(destination) => saved.set(Some(payment_export_download_note(&destination))),
            None => saved.set(Some(PAYMENT_EXPORT_UNAVAILABLE.to_owned())),
        }
    });
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let saved_now = saved.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_payment_export_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Export released payment" }
            p { class: "fin-muted", "Exporting generates the retained bank CSV for released payment {payment_number} (amount {amount_text}, date {payment_date}, bank account {bank}). It needs finance.write on a company Finance assignment \u{2014} the server re-checks the permission, company scope and released status, and refuses if the payment changed since it was loaded. Exporting does not settle the payment; record the bank result separately afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payment was exported below. Reopen the payment to see its current record." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare payment export"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending export request\u{2026}" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared payment export" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Payment" } dd { "{current.input.number}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Bank account" } dd { "{current.input.bank_account}" } }
                            div { class: "fin-field", dt { "Payment date" } dd { "{current.input.payment_date}" } }
                        }
                        p { class: "fin-muted", "Exporting uses the secure reference held for this prepared export. Going back discards it \u{2014} prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Exporting\u{2026}" } else { "Export payment file" }
                            }
                            button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| reset_prepared.call(()), "Back" }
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
                                        p { class: "fin-muted", "{uncertain_payment_export_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this export, so no file was generated. Try again resends exactly this export under the same reference; going back discards it." }
                                    }
                                    div { class: "fin-void-actions",
                                        button { class: "fin-btn fin-btn-ghost", disabled: busy, onclick: move |_| submit_cb.call(()), "Try again" }
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| refresh_cb.call(()), "Refresh payment" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(current_receipt) = &receipt_now {
                div { class: "fin-void",
                    p { class: "fin-void-title", "Payment file exported" }
                    p { class: "fin-balance-ok", role: "status", "{payment_export_notice(&current_receipt.exported, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Format" } dd { "{current_receipt.exported.format}" } }
                        div { class: "fin-field", dt { "Rows" } dd { "{current_receipt.exported.rows}" } }
                        div { class: "fin-field", dt { "SHA-256" } dd { "{current_receipt.exported.sha256}" } }
                        div { class: "fin-field", dt { "Amount" } dd { "{money(current_receipt.input.amount_minor, &current_receipt.input.currency)}" } }
                    }
                    pre { class: "fin-export-content", "{current_receipt.exported.content}" }
                    if let Some(message) = &saved_now {
                        p { class: "fin-balance-ok", role: "status", "{message}" }
                    }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: !payment_export_matches(&current_receipt.exported, &current_receipt.input),
                            onclick: move |_| save_cb.call(()),
                            "{payment_export_download_label()}"
                        }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the payment record\u{2026}" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The export was confirmed, but the payment record could not be re-read ({error_line(error)}). Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(None))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The export was confirmed, but the payment could not be found on re-read. Reopen this payment before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(Some(found)))) => match confirm_payment_export(&current_receipt.exported, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified \u{2014} the payment record is still released with the same terms. Send the CSV to the bank, then record the bank result to settle this payment." }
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

#[cfg(test)]
mod payment_export_tests {
    use super::*;

    fn access(write: bool) -> Access {
        Access {
            read: true,
            write,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        }
    }

    fn detail(status: &str, bank: Option<&str>, write: bool) -> PaymentDetail {
        PaymentDetail {
            payment: Payment {
                id: "pay-1".to_owned(),
                number: "PAY-1".to_owned(),
                kind: "payment".to_owned(),
                counterparty: "Acme".to_owned(),
                payment_date: "2026-09-20".to_owned(),
                amount_minor: 34672,
                outstanding_minor: 34672,
                currency: "THB".to_owned(),
                status: status.to_owned(),
            },
            withheld_minor: 0,
            bank_account: bank.map(str::to_owned),
            journal_id: Some("journal-1".to_owned()),
            party_id: Some("party-1".to_owned()),
            party_code: Some("SUP-1".to_owned()),
            settlement_invoice_id: None,
            version: 3,
            created_by: "creator-1".to_owned(),
            approved_by: Some("approver-1".to_owned()),
            released_by: Some("releaser-1".to_owned()),
            allocations: Vec::new(),
            access: access(write),
            current_user_id: Some("user-1".to_owned()),
        }
    }

    const CSV: &str = "payment_id,payment_number,payment_date,currency,amount,bank_account\n\"pay-1\",\"PAY-1\",\"2026-09-20\",\"THB\",\"346.72\",\"acct-1\"";
    const RECEIPT_SHA256: &str =
        "8b97f6e7bdf975022acce73a90baf9d51bb04b8e95399cac70874a537253ad52";
    const RAW_SHA256: &str =
        "16e47c36f6ca92eb7382ea6a17ce4a1a4a037a63da5bc6451b1dceaf9ec85a85";

    fn exported(rows: i64, settlement_required: bool) -> ExportedPaymentFile {
        ExportedPaymentFile {
            format: "csv".to_owned(),
            rows,
            sha256: RECEIPT_SHA256.to_owned(),
            content: CSV.to_owned(),
            settlement_required,
        }
    }

    #[test]
    fn released_payment_can_export() {
        let found = detail("released", Some("bank-1"), true);
        assert!(can_export_payment(&found));
        assert_eq!(payment_export_note(&found), None);
        let draft = build_payment_export(&found).expect("export draft");
        assert_eq!(draft.ids, vec!["pay-1".to_owned()]);
        assert_eq!(draft.bank_account, "bank-1");
        assert_eq!(draft.amount_minor, 34672);
        assert!(payment_export_matches(&exported(1, true), &draft));
        assert!(!payment_export_matches(&exported(2, true), &draft));
        assert!(!payment_export_matches(&exported(1, false), &draft));
        let notice = payment_export_notice(&exported(1, true), &draft);
        assert!(notice.contains("PAY-1"), "{notice}");
        assert!(notice.contains("Settlement is still required"), "{notice}");
        assert!(confirm_payment_export(&exported(1, true), &draft, &found).is_ok());
    }

    #[test]
    fn payment_export_gating_mirrors_server() {
        let draft_state = detail("draft", Some("bank-1"), true);
        assert!(!can_export_payment(&draft_state));
        assert!(payment_export_note(&draft_state)
            .unwrap()
            .contains("approved and released"));
        let approved = detail("approved", Some("bank-1"), true);
        assert!(!can_export_payment(&approved));
        assert!(payment_export_note(&approved)
            .unwrap()
            .contains("must be released"));
        let settled = detail("settled", Some("bank-1"), true);
        assert!(!can_export_payment(&settled));
        assert!(payment_export_note(&settled)
            .unwrap()
            .contains("settled"));
        let no_bank = detail("released", None, true);
        assert!(!can_export_payment(&no_bank));
        assert!(payment_export_note(&no_bank)
            .unwrap()
            .contains("bank ledger account"));
        let viewer = detail("released", Some("bank-1"), false);
        assert!(!can_export_payment(&viewer));
        assert!(payment_export_note(&viewer)
            .unwrap()
            .contains("finance.write"));
        assert!(build_payment_export(&viewer).is_err());
    }

    #[test]
    fn payment_export_confirm_rejects_changed_terms() {
        let found = detail("released", Some("bank-1"), true);
        let draft = build_payment_export(&found).expect("export draft");
        let mut settled = found.clone();
        settled.payment.status = "settled".to_owned();
        assert!(confirm_payment_export(&exported(1, true), &draft, &settled).is_err());
        let mut changed = found.clone();
        changed.payment.amount_minor += 1;
        assert!(confirm_payment_export(&exported(1, true), &draft, &changed).is_err());
        let mut other_bank = found.clone();
        other_bank.bank_account = Some("bank-2".to_owned());
        assert!(confirm_payment_export(&exported(1, true), &draft, &other_bank).is_err());
    }

    #[test]
    fn payment_export_matches_receipt_sha_and_keeps_raw_for_download() {
        let found = detail("released", Some("bank-1"), true);
        let draft = build_payment_export(&found).expect("export draft");
        let good = exported(1, true);
        assert_eq!(good.sha256, RECEIPT_SHA256);
        assert_ne!(good.sha256, RAW_SHA256);
        assert!(payment_export_matches(&good, &draft));
        assert!(erpx_client::visit_download::verified(
            good.content.as_bytes(),
            good.content.len(),
            RAW_SHA256,
        ));
        let script = payment_export_download_script(&good, &draft).expect("download script");
        assert!(script.contains("pay-1"), "{script}");
        assert!(script.contains("acct-1"), "{script}");
        assert!(script.contains(PAYMENT_EXPORT_FILENAME), "{script}");
        let mut raw = good.clone();
        raw.sha256 = RAW_SHA256.to_owned();
        assert!(!payment_export_matches(&raw, &draft));
        assert!(confirm_payment_export(&raw, &draft, &found).is_err());
        assert!(payment_export_download_script(&raw, &draft).is_none());
        let mut tampered = good.clone();
        tampered.content = tampered.content.replace("346.72", "346.73");
        assert!(!payment_export_matches(&tampered, &draft));
        assert!(confirm_payment_export(&tampered, &draft, &found).is_err());
        assert!(payment_export_download_script(&tampered, &draft).is_none());
        assert!(!erpx_client::visit_download::verified(
            tampered.content.as_bytes(),
            tampered.content.len(),
            RAW_SHA256,
        ));
        let mut appended = good.clone();
        appended.content.push('\n');
        assert!(!payment_export_matches(&appended, &draft));
        assert!(payment_export_download_script(&appended, &draft).is_none());
        let mut zero = good;
        zero.sha256 = "0".repeat(64);
        assert!(!payment_export_matches(&zero, &draft));
        assert!(payment_export_download_script(&zero, &draft).is_none());
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreparedPaymentCreate {
    input: PaymentCreateDraft,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentCreateAttempt {
    key: String,
    input: PaymentCreateDraft,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PaymentCreateReceipt {
    created: CreatedPayment,
    input: PaymentCreateDraft,
}

fn held_payment_create_uncertain(
    held: Option<&PreparedPaymentCreate>,
    failed: Option<&(String, FinanceError)>,
) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_payment_create_line(held: &PreparedPaymentCreate) -> String {
    format!(
        "Result unknown: this payment may already have been created ({} {}). Try again resends exactly this payment under the same reference, so it cannot create twice. Terms are locked until this resolves — check the payments list, or reload, to see whether it landed before changing anything.",
        held.input.kind_label, held.input.input.payment_number
    )
}

#[allow(non_snake_case)]
fn PaymentCreateView(
    port: Arc<dyn FinancePort>,
    access: Access,
    invoices: Vec<Invoice>,
    payments: Vec<Payment>,
    done: Callback<()>,
) -> Element {
    if access.can_write() {
        PaymentCreateForm(port, access, invoices, payments, done)
    } else {
        match pay_create_note(&access) {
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
fn PaymentCreateForm(
    port: Arc<dyn FinancePort>,
    access: Access,
    invoices: Vec<Invoice>,
    payments: Vec<Payment>,
    done: Callback<()>,
) -> Element {
    let mut kind_sel = use_signal(|| "payment".to_owned());
    let mut number_in = use_signal(String::new);
    let mut date_in = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut amount_in = use_signal(String::new);
    let mut party_in = use_signal(String::new);
    let mut bank_in = use_signal(String::new);
    let mut settlement_sel = use_signal(String::new);
    let mut correction_sel = use_signal(String::new);
    let mut prepared = use_signal(|| None::<PreparedPaymentCreate>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<PaymentCreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut receipt = use_signal(|| None::<PaymentCreateReceipt>);
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_payment(&a.input.input, &a.key).await,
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
                receipt.set(Some(PaymentCreateReceipt {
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
                Some(_) => Some(p.list_payments().await),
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
        if held_payment_create_uncertain(held.as_ref(), failed_now.as_ref()) {
            if let Some(held_item) = &held {
                prep_error.set(Some(uncertain_payment_create_line(held_item)));
            }
            return;
        }
        match build_payment_create(
            &access_prepare,
            &kind_sel.read().clone(),
            &number_in.read().clone(),
            &date_in.read().clone(),
            &currency_in.read().clone(),
            &amount_in.read().clone(),
            &party_in.read().clone(),
            &bank_in.read().clone(),
            &settlement_sel.read().clone(),
            &correction_sel.read().clone(),
        ) {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                match erpx_client::new_intent_nonce().and_then(|nonce| payment_create_key(&nonce))
                {
                    Some(key) => {
                        prepared.set(Some(PreparedPaymentCreate { input, key }));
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
        attempt.set(Some(PaymentCreateAttempt {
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
    let number_now = number_in.read().clone();
    let date_now = date_in.read().clone();
    let currency_now = currency_in.read().clone();
    let amount_now = amount_in.read().clone();
    let party_now = party_in.read().clone();
    let bank_now = bank_in.read().clone();
    let settlement_now = settlement_sel.read().clone();
    let correction_now = correction_sel.read().clone();
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let receipt_now = receipt.read().clone();
    let receipt_got = receipt_res.read();
    let busy = attempt.read().is_some();
    let uncertain = *latched_uncertain.read()
        || held_payment_create_uncertain(prepared_now.as_ref(), failed_now.as_ref());
    let locked = receipt_now.is_some() || uncertain;
    rsx! {
        div { class: "fin-void",
            p { class: "fin-void-title", "Create a payment" }
            p { class: "fin-muted", "Creating plans one Company payment or receipt draft. It requires finance.write — the server re-checks it, the party and bank account, and any settlement invoice. Approval and release stay separate reviewed steps afterwards." }
            if receipt_now.is_some() {
                p { class: "fin-muted", "This payment was created below. It appears in the list above as a draft." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if receipt_now.is_none() {
                label { class: "fin-label", r#for: "fin-pay-kind", "Kind" }
                select {
                    id: "fin-pay-kind",
                    class: "fin-select",
                    value: "{kind_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        kind_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    for (value, label) in PAY_KINDS {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-pay-number", "Payment number" }
                input {
                    id: "fin-pay-number",
                    class: "fin-input",
                    value: "{number_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        number_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-date", "Payment date" }
                input {
                    id: "fin-pay-date",
                    class: "fin-input",
                    value: "{date_now}",
                    disabled: busy || locked,
                    placeholder: "YYYY-MM-DD",
                    oninput: move |event| {
                        date_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-currency", "Currency" }
                input {
                    id: "fin-pay-currency",
                    class: "fin-input",
                    value: "{currency_now}",
                    disabled: busy || locked,
                    placeholder: "THB",
                    oninput: move |event| {
                        currency_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-amount", "Amount" }
                input {
                    id: "fin-pay-amount",
                    class: "fin-input",
                    value: "{amount_now}",
                    disabled: busy || locked,
                    placeholder: "0.00",
                    oninput: move |event| {
                        amount_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-party", "Customer or supplier id" }
                input {
                    id: "fin-pay-party",
                    class: "fin-input",
                    value: "{party_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        party_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-bank", "Bank ledger account id" }
                input {
                    id: "fin-pay-bank",
                    class: "fin-input",
                    value: "{bank_now}",
                    disabled: busy || locked,
                    oninput: move |event| {
                        bank_in.set(event.value());
                        reset_prepared.call(());
                    },
                }
                label { class: "fin-label", r#for: "fin-pay-settlement", "Settlement invoice" }
                select {
                    id: "fin-pay-settlement",
                    class: "fin-select",
                    value: "{settlement_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        settlement_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    option { value: "", "No settlement invoice" }
                    for invoice in invoices.clone() {
                        option { key: "{invoice.id}", value: "{invoice.id}", "{invoice.number} · {invoice.counterparty} · {invoice.state}" }
                    }
                }
                label { class: "fin-label", r#for: "fin-pay-correction", "Correction of payment" }
                select {
                    id: "fin-pay-correction",
                    class: "fin-select",
                    value: "{correction_now}",
                    disabled: busy || locked,
                    onchange: move |event| {
                        correction_sel.set(event.value());
                        reset_prepared.call(());
                    },
                    option { value: "", "None" }
                    for payment in payments.clone() {
                        option { key: "{payment.id}", value: "{payment.id}", "{payment.number} · {payment.status}" }
                    }
                }
                if prepared_now.is_none() {
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn",
                            disabled: busy || locked,
                            onclick: move |_| prepare_cb.call(()),
                            "Prepare payment"
                        }
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending payment creation…" }
                }
                if let Some(current) = &prepared_now {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared payment" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Kind" } dd { "{current.input.kind_label}" } }
                            div { class: "fin-field", dt { "Payment number" } dd { "{current.input.input.payment_number}" } }
                            div { class: "fin-field", dt { "Payment date" } dd { "{current.input.input.payment_date}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.input.currency}" } }
                            div { class: "fin-field", dt { "Amount" } dd { "{money(current.input.amount_minor, &current.input.input.currency)}" } }
                            div { class: "fin-field", dt { "Customer or supplier" } dd { "{current.input.input.party_id.clone().unwrap_or_default()}" } }
                            div { class: "fin-field", dt { "Bank ledger account" } dd { "{current.input.input.bank_account.clone().unwrap_or_default()}" } }
                            div { class: "fin-field", dt { "Settlement invoice" } dd { "{payment_link_label(&current.input.input.settlement_invoice_id)}" } }
                            div { class: "fin-field", dt { "Correction of" } dd { "{payment_link_label(&current.input.input.correction_payment_id)}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this payment. Editing any field discards it — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| submit_cb.call(()),
                                if busy { "Creating…" } else { "Create payment" }
                            }
                            button {
                                class: "fin-btn fin-btn-ghost",
                                disabled: busy,
                                onclick: move |_| refresh_cb.call(()),
                                "Refresh payments"
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_payment_create_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this payment, so no payment was created. Try again resends exactly this payment under the same reference; editing any field discards it." }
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
                                            "Refresh payments"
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
                    p { class: "fin-void-title", "Payment created" }
                    p { class: "fin-balance-ok", role: "status", "{payment_create_notice(&current_receipt.created, &current_receipt.input)}" }
                    dl { class: "fin-fields",
                        div { class: "fin-field", dt { "Kind" } dd { "{current_receipt.input.kind_label}" } }
                        div { class: "fin-field", dt { "Payment number" } dd { "{current_receipt.input.input.payment_number}" } }
                        div { class: "fin-field", dt { "Payment date" } dd { "{current_receipt.input.input.payment_date}" } }
                        div { class: "fin-field", dt { "Amount" } dd { "{money(current_receipt.input.amount_minor, &current_receipt.input.input.currency)}" } }
                        div { class: "fin-field", dt { "Status" } dd { "{current_receipt.created.status}" } }
                        div { class: "fin-field", dt { "Version" } dd { "{current_receipt.created.version}" } }
                    }
                    match (*receipt_got).as_ref() {
                        None => rsx! { p { class: "fin-muted", role: "status", aria_live: "polite", "Confirming against the payments record…" } },
                        Some(None) => rsx! {},
                        Some(Some(Err(error))) => rsx! {
                            div { class: "fin-void-fail",
                                p { class: "fin-error", role: "alert", "The payment was created, but the payments could not be re-read ({error_line(error)}). Reopen the payments list before doing anything else with it." }
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| retry_receipt.call(()), "Try again" }
                                }
                            }
                        },
                        Some(Some(Ok(found))) => match confirm_payment_create(&current_receipt.created, &current_receipt.input, found) {
                            Ok(()) => rsx! {
                                p { class: "fin-balance-ok", role: "status", "Verified — the created payment appears in the payments list with this number, amount and status." }
                            },
                            Err(message) => rsx! {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{message} Reopen the payments list before doing anything else with it." }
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
pub fn PaymentList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            PaymentListBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn PaymentListBodyView(port: AppPort, holding_slug: String) -> Element {
    PaymentListBody(port.0, holding_slug)
}

#[component]
fn PaymentCreateChildView(
    port: PayPort,
    access: Access,
    invoices: Vec<Invoice>,
    payments: Vec<Payment>,
    done: Callback<()>,
) -> Element {
    PaymentCreateView(port.0, access, invoices, payments, done)
}

async fn scoped_payment_workspace(
    port: &dyn FinancePort,
    id: &str,
) -> Result<Option<(crate::port::PaymentWorkspace, Option<String>)>, FinanceError> {
    if id.is_empty() {
        return Ok(None);
    }
    let scope = port.invoice_post_scope();
    let workspace = port.get_payment_workspace(id).await?;
    if port.invoice_post_scope() != scope
        || workspace
            .as_ref()
            .is_some_and(|record| record.detail.payment.id != id)
    {
        return Err(FinanceError::Unavailable(
            "Payment scope changed. Reload the record.".into(),
        ));
    }
    Ok(workspace.map(|record| (record, scope)))
}

fn payment_panel(
    port: &Arc<dyn FinancePort>,
    workspace: &crate::port::PaymentWorkspace,
    scope: &Option<String>,
    mut receipt: Signal<Option<crate::port::SettlementReceipt>>,
    refreshed: Callback<()>,
    retry: Callback<()>,
) -> Element {
    if scope != &port.invoice_post_scope() {
        return fail_block(
            &FinanceError::Unavailable("Payment scope changed. Reload the record.".into()),
            retry,
        );
    }
    let detail = &workspace.detail;
    if let Some(note) = payment_denied_note(&detail.access) {
        return rsx! { p { class: "fin-error", role: "alert", "{note}" } };
    }
    rsx! {
        div { key: "{detail.payment.id}",
            {payment_detail(detail)}
            PaymentDecisionView { port: PayPort(port.clone()), detail: detail.clone(), done: refreshed }
            if let Some(stamp) = scope {
                PaymentAllocateView {
                    key: "allocate-{stamp}-{detail.payment.id}-{detail.version}",
                    port: PayPort(port.clone()),
                    detail: detail.clone(),
                    scope: stamp.clone(),
                    done: refreshed
                }
            }
            if let Some(stamp) = scope {
                PaymentReverseView {
                    key: "reverse-{stamp}-{detail.payment.id}-{detail.version}",
                    port: PayPort(port.clone()),
                    detail: detail.clone(),
                    scope: stamp.clone(),
                    done: refreshed
                }
            }
            if let Some(input) = &workspace.settlement {
                PaymentSettlementView { key: "{detail.payment.id}-{detail.version}", port: PayPort(port.clone()), settlement: input.clone(), done: refreshed, confirmed: move |value| receipt.set(value) }
            }
            if let Some(stamp) = scope.as_ref().filter(|_| detail.has_settlement_evidence()) {
                PaymentEvidenceView {
                    key: "{stamp}-{detail.payment.id}-{detail.version}",
                    port: PayPort(port.clone()),
                    scope: stamp.clone(),
                    detail: detail.clone(),
                    receipt: receipt.read().clone()
                }
            }
            SalesReceiptIssueView { port: PayPort(port.clone()), detail: detail.clone(), done: refreshed }
            if let Some(stamp) = scope.as_ref() {
                PaymentExportView { key: "payment-export-{stamp}-{detail.payment.id}-{detail.version}", port: PayPort(port.clone()), detail: detail.clone(), scope: stamp.clone(), done: refreshed }
            }
        }
    }
}

pub fn payment_obligation_due(item: &crate::port::PaymentObligation) -> &str {
    item.due_date.as_deref().unwrap_or("\u{2014}")
}

pub fn payment_obligation_statuses(items: &[crate::port::PaymentObligation]) -> Vec<String> {
    let mut statuses: Vec<String> = Vec::new();
    for item in items {
        if !statuses.contains(&item.status) {
            statuses.push(item.status.clone());
        }
    }
    statuses.sort();
    statuses
}

pub fn filter_payment_obligations<'a>(
    items: &'a [crate::port::PaymentObligation],
    source: &str,
    status: &str,
) -> Vec<&'a crate::port::PaymentObligation> {
    items
        .iter()
        .filter(|item| {
            (source.is_empty() || item.source_type == source)
                && (status.is_empty() || item.status == status)
        })
        .collect()
}

pub fn payment_obligation_totals(
    items: &[&crate::port::PaymentObligation],
) -> Vec<(String, i64)> {
    let mut totals: Vec<(String, i64)> = Vec::new();
    for item in items {
        match totals.iter_mut().find(|(currency, _)| currency == &item.currency) {
            Some((_, total)) => {
                *total = total.checked_add(item.amount_minor).unwrap_or(i64::MAX);
            }
            None => totals.push((item.currency.clone(), item.amount_minor)),
        }
    }
    totals
}

pub fn payment_obligation_summary(items: &[&crate::port::PaymentObligation]) -> String {
    let lead = format!(
        "{} {}",
        items.len(),
        if items.len() == 1 { "obligation" } else { "obligations" }
    );
    let totals = payment_obligation_totals(items);
    if totals.is_empty() {
        lead
    } else {
        let parts = totals
            .iter()
            .map(|(currency, amount)| format!("{currency} {}", money(*amount, "")))
            .collect::<Vec<String>>()
            .join(" · ");
        format!("{lead} · {parts}")
    }
}

pub(super) fn listed_payment<'a>(page: Option<&PaymentPage>, selected: Option<&'a str>) -> Option<&'a str> {
    let page = page?;
    selected.filter(|id| page.access.read && page.items.iter().any(|row| row.id == *id))
}

#[allow(non_snake_case)]
fn PaymentListBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope_now = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    let mut live_scope = use_signal(|| scope_now.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut obl_source_in = use_signal(String::new);
    let mut obl_status_in = use_signal(String::new);
    let mut obl_source = use_signal(String::new);
    let mut obl_status = use_signal(String::new);
    let mut rec_q_in = use_signal(String::new);
    let mut rec_status_in = use_signal(String::new);
    let mut rec_filters = use_signal(crate::port::PaymentListFilters::default);
    let mut rec_stack = use_signal(Vec::<Option<String>>::new);
    let receipt = use_signal(|| None::<crate::port::SettlementReceipt>);
    if *live_scope.read() != scope_now {
        live_scope.set(scope_now.clone());
        picked.set(None);
        obl_source_in.set(String::new());
        obl_status_in.set(String::new());
        obl_source.set(String::new());
        obl_status.set(String::new());
        rec_q_in.set(String::new());
        rec_status_in.set(String::new());
        rec_filters.set(crate::port::PaymentListFilters::default());
        rec_stack.set(Vec::new());
    }
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = live_scope.read().clone();
            (stamp, p.list_payments().await)
        }
    });
    let fourth = port.clone();
    let obligations_res = use_resource(move || {
        let p = fourth.clone();
        async move {
            let stamp = live_scope.read().clone();
            (stamp, p.list_payment_obligations().await)
        }
    });
    let fifth = port.clone();
    let records_res = use_resource(move || {
        let p = fifth.clone();
        async move {
            let stamp = live_scope.read().clone();
            let filters = rec_filters.read().clone();
            let cursor = rec_stack.read().last().cloned().flatten();
            (stamp, p.list_payments_filtered(&filters, cursor.as_deref()).await)
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(id) => {
                    let stamp = live_scope.read().clone();
                    Some((format!("{stamp}\u{1f}{id}"), scoped_payment_workspace(p.as_ref(), &id).await))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let invoices = use_resource(move || {
        let p = third.clone();
        async move {
            let stamp = live_scope.read().clone();
            (stamp, p.list_invoices(None).await)
        }
    });
    let got = list.read();
    let current = fresh(&*got, &scope_now);
    let (_rows, list_error, denied) = match view(current) {
        View::Ready(page) => {
            let (rows, denied) = payment_list_rows(page);
            (rows, None, denied)
        }
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let page_data: Option<PaymentPage> = match view(current) {
        View::Ready(page) if denied.is_none() => Some(page.clone()),
        View::Ready(_) | View::Fail(_) | View::Wait => None,
    };
    let got_invoices = invoices.read();
    let invoice_items: Vec<Invoice> = match view(fresh(&*got_invoices, &scope_now)) {
        View::Ready(page) if denied.is_none() => page.items.clone(),
        View::Ready(_) | View::Fail(_) | View::Wait => Vec::new(),
    };
    let _waiting = current.is_none();
    let want = picked.read().clone();
    let want_key = want.as_ref().map(|id| format!("{scope_now}\u{1f}{id}"));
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
        let mut o = obligations_res;
        o.restart();
        let mut c = records_res;
        c.restart();
    });
    let got_obligations = obligations_res.read();
    let (obligation_items, obligations_error, obligations_denied, obligations_waiting) =
        match view(fresh(&*got_obligations, &scope_now)) {
            View::Ready(page) => match payment_denied_note(&page.access) {
                Some(note) => (Vec::new(), None, Some(note), false),
                None => (page.items.clone(), None, None, false),
            },
            View::Fail(error) => (Vec::new(), Some(error.clone()), None, false),
            View::Wait => (Vec::new(), None, None, true),
        };
    let applied_source = obl_source.read().clone();
    let applied_status = obl_status.read().clone();
    let visible_obligations = filter_payment_obligations(
        &obligation_items,
        &applied_source,
        &applied_status,
    );
    let obligation_statuses = payment_obligation_statuses(&obligation_items);
    let obligation_summary = payment_obligation_summary(&visible_obligations);
    let got_records = records_res.read();
    let (record_items, records_error, records_denied, records_waiting, records_next) =
        match view(fresh(&*got_records, &scope_now)) {
            View::Ready(page) => match payment_denied_note(&page.access) {
                Some(note) => (Vec::new(), None, Some(note), false, None),
                None => (
                    page.items.clone(),
                    None,
                    None,
                    false,
                    page.next_cursor.clone(),
                ),
            },
            View::Fail(error) => (Vec::new(), Some(error.clone()), None, false, None),
            View::Wait => (Vec::new(), None, None, true, None),
        };
    let record_rows: Vec<Row> = record_items.iter().map(payment_row).collect();
    let applied_filters = rec_filters.read().clone();
    let obl_source_now = obl_source_in.read().clone();
    let obl_status_now = obl_status_in.read().clone();
    let rec_q_now = rec_q_in.read().clone();
    let rec_status_now = rec_status_in.read().clone();
    let has_prev_page = !rec_stack.read().is_empty();
    let retry_obligations = Callback::new(move |_: ()| {
        let mut r = obligations_res;
        r.restart();
    });
    let retry_records = Callback::new(move |_: ()| {
        rec_stack.set(Vec::new());
        let mut r = records_res;
        r.restart();
    });
    let apply_obligations = Callback::new(move |_: ()| {
        obl_source.set(obl_source_in.read().clone());
        obl_status.set(obl_status_in.read().clone());
    });
    let clear_obligations = Callback::new(move |_: ()| {
        obl_source_in.set(String::new());
        obl_status_in.set(String::new());
        obl_source.set(String::new());
        obl_status.set(String::new());
    });
    let apply_records = Callback::new(move |_: ()| {
        rec_filters.set(crate::port::PaymentListFilters {
            q: rec_q_in.read().trim().chars().take(180).collect(),
            status: rec_status_in.read().clone(),
        });
        rec_stack.set(Vec::new());
        picked.set(None);
        let mut r = records_res;
        r.restart();
    });
    let upcoming_page = records_next.clone();
    let next_records = Callback::new(move |_: ()| {
        if let Some(next) = upcoming_page.clone() {
            rec_stack.write().push(Some(next));
            let mut r = records_res;
            r.restart();
        }
    });
    let prev_records = Callback::new(move |_: ()| {
        rec_stack.write().pop();
        let mut r = records_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Payments", &holding_slug)}
            section { class: "fin-card", aria_label: "Payment obligations",
                h2 { class: "fin-h2", "Payment obligations" }
                p { class: "fin-muted", "Amounts are grouped by source. Open a row to continue in the owning workflow; the queue never bypasses its source authorization or approval controls." }
                div { class: "fin-form-row",
                    div {
                        label { class: "fin-label", r#for: "fin-payment-source", "Source" }
                        select {
                            id: "fin-payment-source",
                            class: "fin-select",
                            value: "{obl_source_now}",
                            onchange: move |event| obl_source_in.set(event.value()),
                            option { value: "", "All sources" }
                            option { value: "generic_payment", "Customer/supplier payments" }
                            option { value: "supplier_batch", "Supplier batches" }
                            option { value: "refund", "Refunds" }
                            option { value: "people_payment", "Payroll, expense and contractor" }
                        }
                    }
                    div {
                        label { class: "fin-label", r#for: "fin-payment-obligation-status", "Status" }
                        select {
                            id: "fin-payment-obligation-status",
                            class: "fin-select",
                            value: "{obl_status_now}",
                            onchange: move |event| obl_status_in.set(event.value()),
                            option { value: "", "All statuses" }
                            for status in obligation_statuses.clone() {
                                option { key: "{status}", value: "{status}", "{status}" }
                            }
                        }
                    }
                }
                div { class: "fin-form-row",
                    button { class: "fin-btn", onclick: move |_| apply_obligations.call(()), "Filter" }
                    if !applied_source.is_empty() || !applied_status.is_empty() {
                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| clear_obligations.call(()), "Clear filters" }
                    }
                }
                if obligations_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &obligations_error {
                    {fail_block(error, retry_obligations)}
                }
                if let Some(note) = &obligations_denied {
                    p { class: "fin-error", role: "alert", "{note}" }
                }
                if !obligations_waiting && obligations_error.is_none() && obligations_denied.is_none() {
                    p { class: "fin-muted", role: "status", "{obligation_summary}" }
                    p { class: "fin-muted", "Counts and totals cover the loaded most-recent obligations only." }
                    if applied_source == "people_payment" {
                        p { class: "fin-muted", "Payroll, expense and contractor payment batches are not available on this connection." }
                    }
                    if visible_obligations.is_empty() {
                        p { class: "fin-muted", "No payment obligations match these filters." }
                    }
                    div { class: "fin-rows",
                        for item in visible_obligations.clone() {
                            div { key: "{item.source_type}:{item.id}", class: "fin-row",
                                span {
                                    span { class: "fin-row-title", "{item.source_label}" }
                                    span { class: "fin-row-sub", "{item.source_id} · {payment_obligation_due(item)} · {item.status}" }
                                    span { class: "fin-row-sub", "{item.next_action}" }
                                }
                                span { class: "fin-row-amount", "{money(item.amount_minor, &item.currency)}" }
                            }
                        }
                    }
                }
            }
            section { class: "fin-card", aria_label: "Payment records",
                h2 { class: "fin-h2", "Payment records" }
                p { class: "fin-muted", "Open an existing record to inspect allocations, accounting and retained corrections. Each amount stays in its transaction currency." }
                p { class: "fin-muted", "Search covers the loaded most-recent records only." }
                div { class: "fin-form-row",
                    div {
                        label { class: "fin-label", r#for: "fin-payment-search", "Find payment records" }
                        input {
                            id: "fin-payment-search",
                            class: "fin-input",
                            r#type: "text",
                            placeholder: "Payment number or party",
                            value: "{rec_q_now}",
                            oninput: move |event| rec_q_in.set(event.value()),
                        }
                    }
                    div {
                        label { class: "fin-label", r#for: "fin-payment-record-status", "Payment status" }
                        select {
                            id: "fin-payment-record-status",
                            class: "fin-select",
                            value: "{rec_status_now}",
                            onchange: move |event| rec_status_in.set(event.value()),
                            option { value: "", "All statuses" }
                            option { value: "draft", "draft" }
                            option { value: "approved", "approved" }
                            option { value: "released", "released" }
                            option { value: "settled", "settled" }
                            option { value: "voided", "voided" }
                        }
                    }
                }
                button { class: "fin-btn", onclick: move |_| apply_records.call(()), "Find records" }
                if records_waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &records_error {
                    {fail_block(error, retry_records)}
                } else if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if let Some(note) = &records_denied {
                    p { class: "fin-error", role: "alert", "{note}" }
                } else if let Some(note) = &denied {
                    p { class: "fin-error", role: "alert", "{note}" }
                }
                if !records_waiting && records_error.is_none() && records_denied.is_none() && denied.is_none() && record_rows.is_empty() {
                    if applied_filters.is_empty() && !has_prev_page {
                        div { class: "fin-empty",
                            p { class: "fin-empty-title", "No payments yet" }
                            p { class: "fin-muted", "Controlled payments and receipts will appear here as soon as they arrive." }
                        }
                    } else {
                        p { class: "fin-muted", "No payment records match this search among the loaded records." }
                    }
                }
                div { class: "fin-rows",
                    for row in record_rows.clone() {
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
                if records_error.is_none() && records_denied.is_none() && !record_rows.is_empty() {
                    div { class: "fin-form-row",
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: !has_prev_page,
                            onclick: move |_| prev_records.call(()),
                            "Previous"
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: records_next.is_none(),
                            onclick: move |_| next_records.call(()),
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = listed_payment(page_data.as_ref(), want.as_deref()) {
                section { class: "fin-card", aria_label: "Payment record",
                    h2 { class: "fin-h2", "Payment {id}" }
                    match (*got_record).as_ref().and_then(|came| want_key.as_deref().and_then(|key| fresh(came, key))) {
                        None => rsx! { p { class: "fin-muted", "Loading…" } },
                        Some(Err(error)) => fail_block(error, retry_record),
                        Some(Ok(Some((workspace, scope)))) => payment_panel(&port, workspace, scope, receipt, refreshed, retry_record),
                        Some(Ok(None)) => not_found("Payment not found"),
                    }
                }
            }
            if let Some(page) = &page_data {
                section { class: "fin-card", aria_label: "New payment",
                    h2 { class: "fin-h2", "New payment" }
                    div { key: "{scope_now}",
                        PaymentCreateChildView { port: PayPort(port.clone()), access: page.access.clone(), invoices: invoice_items.clone(), payments: page.items.clone(), done: refreshed }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PaymentRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            PaymentRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn PaymentRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    PaymentRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn PaymentRecordBody(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let receipt = use_signal(|| None::<crate::port::SettlementReceipt>);
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.trim().to_owned();
        async move { scoped_payment_workspace(p.as_ref(), &want).await }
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
                    View::Ready(Some((workspace, scope))) => payment_panel(&port, workspace, scope, receipt, refreshed, retry),
                    View::Ready(None) => not_found("Payment not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PaymentRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Payment", &holding_slug)}
                section { class: "fin-card", aria_label: "Payment record",
                    {not_found("Payment not found")}
                }
            }
        }
    } else {
        PaymentRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn PaymentRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    PaymentRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn PaymentRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Payment", &holding_slug)}
                section { class: "fin-card", aria_label: "Payment record",
                    {not_found("Payment not found")}
                }
            }
        }
    } else {
        PaymentRecordPane(port, holding_slug, id)
    }
}
