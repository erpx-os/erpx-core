//! Native Finance VAT tax register commands.
pub use crate::adapters::finance_tax_register_command::{
    PrepareVatCorrectionRequest, ReviewVatCorrectionRequest, ReviewVatEntryRequest, VatCommandActor,
    VatCommandFacts, VatCommerceReturnGuardPort, VatCorrectionInput,
    VatCorrectionResult, VatEntryInput, VatEntryPlan, VatEntryResult, VatExportResult,
    VatFilingInput, VatPackageInput, VatPackageResult, VatPorts, VatResultFacts, VatReviewInput,
    VatReviewResult, VatSource, approve_vat_package, export_vat_package, file_vat_package,
    lock_finance_tax_register_command_sources, prepare_vat_correction, prepare_vat_entry,
    prepare_vat_package, review_vat_correction, review_vat_entry, supersede_vat_package,
    validate_vat_correction, validate_vat_entry, validate_vat_filing, validate_vat_package,
    validate_vat_review,
};
