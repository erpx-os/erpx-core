//! Native Finance Thai statutory document commands.
pub use crate::adapters::finance_thai_document_command::{
    THAI_ORDINARY_VAT, THAI_PACK_FROM, THAI_PACK_TO, ThaiCommerceLinesPort,
    ThaiDocumentChangeInput, ThaiDocumentChangeResult, ThaiDocumentCommandActor,
    ThaiDocumentCommandFacts, ThaiDocumentDecision, ThaiDocumentDecisionInput, ThaiDocumentDecisionResult,
    ThaiDocumentPorts, ThaiInvoiceIssueInput, ThaiInvoiceLine, ThaiIssuePlan, ThaiItem,
    ThaiSnapshot, ThaiTaxIdentity, ThaiTaxInvoiceIssue, ThaiTaxInvoiceIssueResult, decide_thai_document_change,
    issue_thai_tax_invoice, lock_finance_thai_document_command_sources,
    prepare_thai_document_change, thai_baht_words, thai_tax_pack_json, thai_withholding_amount,
    thai_withholding_categories, thai_withholding_rate, validate_thai_change_input,
    validate_thai_decision_input, validate_thai_issue_input,
};
