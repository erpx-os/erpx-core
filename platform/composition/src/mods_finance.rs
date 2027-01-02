#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_workspace_reads.rs"]
pub mod finance_workspace_reads;

#[path = "finance_accounting_profiles_command.rs"]
pub mod finance_accounting_profiles_command;

#[path = "finance_accrual_command.rs"]
pub mod finance_accrual_command;

#[path = "finance_asset_command.rs"]
pub mod finance_asset_command;

#[path = "finance_bank_match_command.rs"]
pub mod finance_bank_match_command;

#[path = "finance_collection_command.rs"]
pub mod finance_collection_command;

#[path = "finance_configuration_command.rs"]
pub mod finance_configuration_command;

#[path = "finance_consolidation_command.rs"]
pub mod finance_consolidation_command;

#[path = "finance_intercompany_command.rs"]
pub mod finance_intercompany_command;

#[path = "finance_refund_command.rs"]
pub mod finance_refund_command;

#[path = "finance_starter_command.rs"]
pub mod finance_starter_command;

#[path = "finance_expense_setup_command.rs"]
pub mod finance_expense_setup_command;

#[path = "finance_tax_identity_command.rs"]
pub mod finance_tax_identity_command;

#[path = "finance_payment_export_stub.rs"]
pub mod finance_payment_export_stub;

#[path = "finance_payment_export.rs"]
pub mod finance_payment_export;

#[path = "finance_export_workspace.rs"]
pub mod finance_export_workspace;

#[path = "finance_company_workspace.rs"]
pub mod finance_company_workspace;

#[cfg(feature = "existing-business")]
#[path = "finance_ops_workspace.rs"]
pub mod finance_ops_workspace;

#[path = "finance_tax_workspace.rs"]
pub mod finance_tax_workspace;

#[cfg(feature = "existing-business")]
#[path = "finance_group_edition_workspace.rs"]
pub mod finance_group_edition_workspace;

#[path = "finance_refund_workspace.rs"]
pub mod finance_refund_workspace;

#[path = "finance_refund_export_recovery.rs"]
pub mod finance_refund_export_recovery;

#[path = "finance_withholding_month_workspace.rs"]
pub mod finance_withholding_month_workspace;

#[cfg(feature = "existing-business")]
#[path = "finance_accrual_workspace.rs"]
pub mod finance_accrual_workspace;

#[path = "finance_aging.rs"]
pub mod finance_aging;

#[path = "finance_calculation_run_detail.rs"]
pub mod finance_calculation_run_detail;

#[path = "finance_charts_list.rs"]
pub mod finance_charts_list;

#[cfg(feature = "existing-business")]
#[path = "finance_intercompany_workspace.rs"]
pub mod finance_intercompany_workspace;

#[path = "finance_periods_list.rs"]
pub mod finance_periods_list;

#[path = "finance_statement_package.rs"]
pub mod finance_statement_package;

#[path = "finance_today.rs"]
pub mod finance_today;

#[path = "finance_instrument_command.rs"]
pub mod finance_instrument_command;

#[path = "finance_asset_policy_command.rs"]
pub mod finance_asset_policy_command;

#[path = "finance_book_adjustment_command.rs"]
pub mod finance_book_adjustment_command;

#[path = "finance_business_contract_command.rs"]
pub mod finance_business_contract_command;

#[path = "finance_billing_correction_command.rs"]
pub mod finance_billing_correction_command;

#[path = "finance_book_rule_command.rs"]
pub mod finance_book_rule_command;

#[path = "finance_company_tool_command.rs"]
pub mod finance_company_tool_command;

#[path = "finance_dimension_command.rs"]
pub mod finance_dimension_command;

#[path = "finance_acquisition_edition_command.rs"]
pub mod finance_acquisition_edition_command;

#[path = "finance_recognition_command.rs"]
pub mod finance_recognition_command;

#[path = "finance_group_edition_command.rs"]
pub mod finance_group_edition_command;

#[path = "finance_ownership_edition_command.rs"]
pub mod finance_ownership_edition_command;

#[path = "finance_plan_command.rs"]
pub mod finance_plan_command;

#[path = "finance_year_closing_command.rs"]
pub mod finance_year_closing_command;

#[path = "finance_calculation_run_command.rs"]
pub mod finance_calculation_run_command;

#[path = "finance_fx_revaluation_command.rs"]
pub mod finance_fx_revaluation_command;

#[path = "finance_period_close_check_command.rs"]
pub mod finance_period_close_check_command;

#[path = "finance_zero_usage_bill_command.rs"]
pub mod finance_zero_usage_bill_command;

#[cfg(any(feature = "existing-business", feature = "field-service"))]
#[path = "finance_journal_review.rs"]
pub mod finance_journal_review;

#[cfg(feature = "private-field-api")]
#[path = "finance_root_aggregate.rs"]
pub mod finance_root_aggregate;

#[cfg(feature = "existing-business")]
#[path = "finance_owner_write.rs"]
pub mod finance_owner_write;

#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
#[path = "finance_payments_list.rs"]
pub mod finance_payments_list;

#[cfg(any(feature = "existing-business", feature = "private-field-api"))]
#[path = "finance_supplier_batch_read.rs"]
pub mod finance_supplier_batch_read;

#[cfg(any(feature = "existing-business", feature = "field-service"))]
#[path = "finance_attachment_binding.rs"]
pub mod finance_attachment_binding;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_bank_http.rs"]
pub mod finance_bank_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_bank_workspace.rs"]
pub mod finance_bank_workspace;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_generic_payment.rs"]
pub mod finance_generic_payment;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_generic_payment_http.rs"]
pub mod finance_generic_payment_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_journal_detail.rs"]
pub mod finance_journal_detail;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_supplier_batch.rs"]
pub mod finance_supplier_batch;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_presentation.rs"]
pub mod finance_presentation;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_service_invoice_flow.rs"]
pub mod finance_service_invoice_flow;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_invoice_flow_command.rs"]
pub mod finance_service_invoice_flow_command;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_journal_flow.rs"]
pub mod finance_field_journal_flow;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_journal_flow_command.rs"]
pub mod finance_field_journal_flow_command;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_work.rs"]
pub mod finance_field_work;

#[cfg(any(
    feature = "existing-business",
    feature = "field-service",
    feature = "finance-field-read"
))]
#[path = "finance_journal_environment.rs"]
pub mod finance_journal_environment;

#[cfg(any(
    feature = "existing-business",
    feature = "field-service",
    feature = "finance-field-read",
    feature = "finance-field-write"
))]
#[path = "finance_production_release.rs"]
pub mod finance_production_release;

#[cfg(feature = "field-service")]
#[path = "finance_journal_review/field_service_parts.rs"]
pub(crate) mod finance_field_service_lineage;

#[cfg(any(feature = "business-http", feature = "finance-field-read"))]
#[path = "finance_journal_detail_http.rs"]
pub mod finance_journal_detail_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_journal_batch.rs"]
pub mod finance_journal_batch;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_journal_create.rs"]
pub mod finance_journal_create;

#[cfg(feature = "field-service")]
#[path = "finance_journal_actor.rs"]
pub(crate) mod finance_journal_actor;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_invoice_post.rs"]
pub mod finance_service_invoice_post;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_invoice_post_http.rs"]
pub mod finance_service_invoice_post_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_due_draft_schedule_command.rs"]
pub mod finance_due_draft_schedule_command;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_due_draft_schedule_http.rs"]
pub mod finance_due_draft_schedule_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_no_charge.rs"]
pub mod finance_service_no_charge;

#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
#[path = "finance_service_no_charge_read.rs"]
pub(crate) mod finance_service_no_charge_read;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_journal_edit.rs"]
pub mod finance_journal_edit;

#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
#[path = "finance_journal_create_http.rs"]
pub mod finance_journal_create_http;

#[cfg(any(feature = "business-http", feature = "finance-field-write"))]
#[path = "finance_journal_edit_http.rs"]
pub mod finance_journal_edit_http;

#[cfg(feature = "field-service")]
#[path = "finance_field_journal_history.rs"]
pub(crate) mod finance_field_journal_history;

#[path = "finance_generic_history.rs"]
pub(crate) mod finance_generic_history;

#[cfg(feature = "field-service")]
#[path = "finance_service_invoice_history.rs"]
pub(crate) mod finance_service_invoice_history;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_create.rs"]
pub mod finance_service_receipt_create;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_http.rs"]
pub mod finance_service_receipt_http;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_review.rs"]
pub mod finance_service_receipt_review;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_bank.rs"]
pub mod finance_service_receipt_bank;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_confirm.rs"]
pub mod finance_service_receipt_confirm;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_payment_allocate.rs"]
pub mod finance_payment_allocate;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_payment_reverse.rs"]
pub mod finance_payment_reverse;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_files_intake_command.rs"]
pub mod finance_field_files_intake_command;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_journal_files.rs"]
pub mod finance_field_journal_files;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_field_journal_files_bind.rs"]
pub(crate) mod finance_field_journal_files_bind;

#[cfg(any(feature = "existing-business", feature = "finance-field-write"))]
#[path = "finance_service_receipt_files.rs"]
pub mod finance_service_receipt_files;
