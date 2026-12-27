use crate::domain::supplier_bill_handoff::{
    BillHandoffBill, MatchedBillLine, MatchedInvoice, assert_bill_invoice_handoff,
    assert_matched_invoice, matched_bill_lines,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub fn handoff_requirement(
    has_history: bool,
    matching_required: bool,
    match_id: Option<&str>,
) -> Result<Option<String>, BusinessError> {
    if !has_history && match_id.is_none() && !matching_required {
        return Ok(None);
    }
    match match_id {
        Some(value) if !value.is_empty() => Ok(Some(value.to_owned())),
        _ => Err(BusinessError::new(
            FailureKind::Conflict,
            "SUPPLIER_BILL_MATCH_REQUIRED",
            if matching_required {
                "Company policy requires an independently approved supplier invoice match before AP can be prepared."
            } else {
                "Use the approved supplier invoice review for this receipt."
            },
        )),
    }
}

pub fn require_invoice_handoff(
    bill: &BillHandoffBill,
    receipt_count: usize,
    fulfillment_id: &str,
    date: &str,
    due_date: &str,
) -> Result<(), BusinessError> {
    assert_bill_invoice_handoff(bill, receipt_count, fulfillment_id, date, due_date)
}

pub fn require_matched_posting(
    bill: &BillHandoffBill,
    invoice: &MatchedInvoice,
) -> Result<Vec<MatchedBillLine>, BusinessError> {
    assert_matched_invoice(bill, invoice)?;
    matched_bill_lines(bill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplier_bill_handoff::BillHandoffBill;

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
    fn no_history_no_policy_no_match_is_ungated() {
        assert_eq!(handoff_requirement(false, false, None).unwrap(), None);
    }

    #[test]
    fn policy_required_match_missing_is_refused() {
        let error = handoff_requirement(false, true, None).unwrap_err();
        assert_eq!(error.code, "SUPPLIER_BILL_MATCH_REQUIRED");
        assert!(error.message.starts_with("Company policy requires"));
    }

    #[test]
    fn history_match_missing_is_refused() {
        let error = handoff_requirement(true, false, None).unwrap_err();
        assert_eq!(error.code, "SUPPLIER_BILL_MATCH_REQUIRED");
        assert_eq!(error.message, "Use the approved supplier invoice review for this receipt.");
    }

    #[test]
    fn supplied_match_reaches_the_handoff_guard() {
        assert_eq!(
            handoff_requirement(true, false, Some("bill-1")).unwrap(),
            Some("bill-1".to_owned())
        );
        assert!(require_invoice_handoff(&bill(), 1, "ful-1", "2026-01-10", "2026-02-10").is_ok());
    }
}
