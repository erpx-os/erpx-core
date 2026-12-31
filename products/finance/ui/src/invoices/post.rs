use crate::port::{Access, InvoiceDetail, PostedInvoice};

pub fn invoice_post_note(detail: &InvoiceDetail, scoped: bool) -> Option<String> {
    if scoped && crate::port::can_post_invoice(detail) {
        None
    } else if crate::port::invoice_post_shape(detail) && !scoped {
        Some(
            "Posting needs a Company Finance assignment. Switch to the Company assignment, then reload this invoice."
                .to_owned(),
        )
    } else if crate::port::invoice_post_shape(detail) {
        Some(
            "Your role can view this invoice but cannot post it. Posting needs the finance.write and finance.approve permissions, and the poster must differ from the creator."
                .to_owned(),
        )
    } else {
        None
    }
}

pub fn invoice_post_notice(receipt: &PostedInvoice, number: &str) -> String {
    format!(
        "Invoice {number} posted \u{2014} server confirms status {} with journal {}.",
        receipt.status, receipt.journal_id
    )
}

pub fn confirm_invoice_post(
    receipt: &PostedInvoice,
    expected_version: i64,
    found: &InvoiceDetail,
) -> Result<(), String> {
    if receipt.id.trim().is_empty() || receipt.id != found.invoice.id {
        return Err(
            "Confirmation mismatch: the confirmed posting is for a different invoice.".into(),
        );
    }
    if receipt.status != "posted" || receipt.journal_id.trim().is_empty() {
        return Err("Confirmation mismatch: the confirmed posting is incomplete.".into());
    }
    if found.invoice.state != "posted" {
        return Err("Confirmation mismatch: the invoice record is not posted.".into());
    }
    let wanted_version = expected_version
        .checked_add(1)
        .ok_or("Confirmation mismatch: the invoice version overflowed.")?;
    if found.version != wanted_version {
        return Err("Confirmation mismatch: the invoice record version differs.".into());
    }
    Ok(())
}

pub fn invoice_is(detail: &InvoiceDetail, id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && detail.invoice.id == id
}

pub fn invoice_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view this invoice.".to_owned())
    }
}
