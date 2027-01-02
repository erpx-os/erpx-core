use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BillHandoffBill {
    pub fulfillment_id: String,
    pub status: String,
    pub quantity_matches: bool,
    pub invoice_date: String,
    pub due_date: String,
    pub currency: String,
    pub supplier_id: String,
    pub expected_subtotal_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub clearing_account_id: String,
    pub payable_account_id: String,
    pub tax_account_id: String,
    pub variance_account_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MatchedInvoice {
    pub currency: String,
    pub kind: String,
    pub party_id: String,
    pub invoice_date: String,
    pub due_date: String,
    pub debit_account_id: String,
    pub credit_account_id: String,
    pub tax_account_id: String,
    pub total_minor: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MatchedBillLine {
    pub account_id: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

fn match_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPLIER_BILL_MATCH_REQUIRED",
        "Use the approved review, its primary receipt and its invoice dates.",
    )
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPLIER_BILL_SOURCE_CHANGED",
        "Review the matched invoice source before posting.",
    )
}

pub fn assert_bill_invoice_handoff(
    bill: &BillHandoffBill,
    receipt_count: usize,
    fulfillment_id: &str,
    date: &str,
    due_date: &str,
) -> Result<(), BusinessError> {
    if bill.fulfillment_id != fulfillment_id
        || bill.status != "approved"
        || !bill.quantity_matches
        || date != bill.invoice_date
        || due_date != bill.due_date
        || receipt_count == 0
    {
        return Err(match_required());
    }
    Ok(())
}

pub fn assert_matched_invoice(
    bill: &BillHandoffBill,
    invoice: &MatchedInvoice,
) -> Result<(), BusinessError> {
    let total = bill.subtotal_minor.checked_add(bill.tax_minor);
    if bill.status != "invoiced"
        || invoice.currency != bill.currency
        || invoice.kind != "payable"
        || invoice.party_id != bill.supplier_id
        || invoice.invoice_date != bill.invoice_date
        || invoice.due_date != bill.due_date
        || invoice.debit_account_id != bill.clearing_account_id
        || invoice.credit_account_id != bill.payable_account_id
        || invoice.tax_account_id != bill.tax_account_id
        || total != Some(invoice.total_minor)
        || invoice.subtotal_minor != bill.subtotal_minor
        || invoice.tax_minor != bill.tax_minor
    {
        return Err(source_changed());
    }
    Ok(())
}

pub fn matched_bill_lines(bill: &BillHandoffBill) -> Result<Vec<MatchedBillLine>, BusinessError> {
    let expected = bill.expected_subtotal_minor;
    let subtotal = bill.subtotal_minor;
    let tax = bill.tax_minor;
    let variance = subtotal
        .checked_sub(expected)
        .ok_or_else(source_changed)?;
    let mut lines = Vec::new();
    if expected != 0 {
        lines.push(MatchedBillLine {
            account_id: bill.clearing_account_id.clone(),
            debit_minor: expected,
            credit_minor: 0,
        });
    }
    if variance != 0 {
        let account_id = bill
            .variance_account_id
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or_else(source_changed)?;
        lines.push(MatchedBillLine {
            account_id,
            debit_minor: if variance > 0 { variance } else { 0 },
            credit_minor: if variance < 0 { -variance } else { 0 },
        });
    }
    if tax != 0 {
        lines.push(MatchedBillLine {
            account_id: bill.tax_account_id.clone(),
            debit_minor: tax,
            credit_minor: 0,
        });
    }
    let total = subtotal.checked_add(tax).ok_or_else(source_changed)?;
    lines.push(MatchedBillLine {
        account_id: bill.payable_account_id.clone(),
        debit_minor: 0,
        credit_minor: total,
    });
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bill() -> BillHandoffBill {
        BillHandoffBill {
            fulfillment_id: "ful-1".into(),
            status: "approved".into(),
            quantity_matches: true,
            invoice_date: "2026-01-10".into(),
            due_date: "2026-02-10".into(),
            currency: "THB".into(),
            supplier_id: "sup-1".into(),
            expected_subtotal_minor: 600_00,
            subtotal_minor: 600_00,
            tax_minor: 42_00,
            clearing_account_id: "clearing".into(),
            payable_account_id: "payable".into(),
            tax_account_id: "tax".into(),
            variance_account_id: Some("variance".into()),
        }
    }

    #[test]
    fn partial_receipt_quantity_mismatch_blocks_handoff() {
        let mut partial = bill();
        partial.quantity_matches = false;
        let error =
            assert_bill_invoice_handoff(&partial, 1, "ful-1", "2026-01-10", "2026-02-10")
                .unwrap_err();
        assert_eq!(error.code, "SUPPLIER_BILL_MATCH_REQUIRED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn approved_first_partial_receipt_hands_off() {
        assert!(assert_bill_invoice_handoff(&bill(), 1, "ful-1", "2026-01-10", "2026-02-10").is_ok());
        assert!(assert_bill_invoice_handoff(&bill(), 0, "ful-1", "2026-01-10", "2026-02-10").is_err());
        assert!(assert_bill_invoice_handoff(&bill(), 1, "ful-2", "2026-01-10", "2026-02-10").is_err());
        assert!(assert_bill_invoice_handoff(&bill(), 1, "ful-1", "2026-01-11", "2026-02-10").is_err());
    }

    #[test]
    fn matched_lines_split_receipt_value_and_price_variance() {
        let mut with_variance = bill();
        with_variance.subtotal_minor = 650_00;
        let lines = matched_bill_lines(&with_variance).unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].account_id, "clearing");
        assert_eq!(lines[0].debit_minor, 600_00);
        assert_eq!(lines[1].account_id, "variance");
        assert_eq!(lines[1].debit_minor, 50_00);
        assert_eq!(lines[1].credit_minor, 0);
        assert_eq!(lines[2].account_id, "tax");
        assert_eq!(lines[2].debit_minor, 42_00);
        assert_eq!(lines[3].account_id, "payable");
        assert_eq!(lines[3].credit_minor, 692_00);
    }

    #[test]
    fn matched_lines_credit_negative_variance() {
        let mut cheaper = bill();
        cheaper.subtotal_minor = 550_00;
        let lines = matched_bill_lines(&cheaper).unwrap();
        assert_eq!(lines[1].debit_minor, 0);
        assert_eq!(lines[1].credit_minor, 50_00);
    }

    #[test]
    fn matched_invoice_must_equal_the_approved_bill() {
        let mut invoiced = bill();
        invoiced.status = "invoiced".into();
        let invoice = MatchedInvoice {
            currency: "THB".into(),
            kind: "payable".into(),
            party_id: "sup-1".into(),
            invoice_date: "2026-01-10".into(),
            due_date: "2026-02-10".into(),
            debit_account_id: "clearing".into(),
            credit_account_id: "payable".into(),
            tax_account_id: "tax".into(),
            total_minor: 642_00,
            subtotal_minor: 600_00,
            tax_minor: 42_00,
        };
        assert!(assert_matched_invoice(&invoiced, &invoice).is_ok());
        let mut foreign = invoice.clone();
        foreign.currency = "USD".into();
        assert_eq!(
            assert_matched_invoice(&invoiced, &foreign).unwrap_err().code,
            "SUPPLIER_BILL_SOURCE_CHANGED"
        );
    }
}
