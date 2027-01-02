use crate::domain::finance_operations_policy::target_kind as finance_target_kind;

/// Finance version targets (retained
/// `isFinanceAttachmentVersionTarget`): finance-operations policy
/// targets plus `invoice_payment` / `supplier_bill`.
pub fn is_finance_version_target(target_type: &str) -> bool {
    finance_target_kind(target_type).is_some()
        || matches!(target_type, "invoice_payment" | "supplier_bill")
}
