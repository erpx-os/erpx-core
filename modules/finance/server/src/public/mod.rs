pub mod asset_accounting;
pub mod asset_acquisition_money;
pub mod asset_purchase_source;
pub mod attachment_target_source;
pub mod attachment_version;
pub mod commerce_goods_journal;
pub mod commerce_order_money;
pub mod commerce_order_party_guard;
pub mod commerce_returns_journal;
pub mod due_draft_schedule;
pub mod field_attachment_routing;
pub mod field_history_candidates;
pub mod field_history_money_lines;
pub mod field_work;
pub mod initial_history_marker_roots;
pub mod journal_batch;
pub mod journal_batch_wire;
pub mod journal_review;
pub mod money_snapshot;
pub mod raw_field_invoice_marker;
pub mod raw_field_journal_marker;
pub mod raw_field_payment_allocation_marker;
pub mod sales_order_credit;
pub use crate::adapters::postgres_journal::PgJournalStore;
pub use crate::adapters::postgres_journal_facts::{
    PgJournalPreparation, PgManualJournalCreateSources, embedded_currency_rules,
};
pub use crate::application::journal::JournalAuthority;
pub use crate::application::journal::JournalTransactionWitness;
pub use crate::application::journal::{
    FinanceActor, FunctionalFxEvidence, JournalChart, JournalDraft, JournalPreparation,
    JournalPreparationPorts, JournalStatus, ManualJournalCreateInput, ManualJournalEditBasis,
    ManualJournalEditInput, ManualJournalEditResult, PreparedJournalResult, prepare_journal,
    validate_manual_journal_edit,
};
pub use crate::domain::calculation_methods::{
    AllocationInput, AllocationResult, ConsolidationInput, ConsolidationResult, FinanceCalculation,
    FinanceCalculationResult, ReconciliationInput, ReconciliationResult, ThaiStatutoryInput,
    ThaiStatutoryResult, calculate_finance,
};
pub use crate::domain::calculation_methods::{
    AllocationLine, DecimalWeight, ReconciliationAllocation, VatReturnResult,
    WithholdingReturnResult,
};
pub use crate::domain::calculations::{
    CashFlowInput, CashFlowResult, ManufacturingInput, ManufacturingResult, MaterialIssue,
    MaterialReceipt, cash_flow, manufacturing_cost, multiply_basis_points,
};
pub use crate::domain::company_money::{
    AllocatedUnits, AllocationWeight, FinanceCollation, ManualRate, ResolvedManualRate,
    allocate_units, convert_currency_units, rate_decimal_units, resolve_manual_rate,
};
pub use crate::domain::company_money::{CurrencyDefinition, CurrencyRules, functional_fx_evidence};
pub use crate::domain::instruments::{
    DepreciationInput, DepreciationPolicy, InstrumentInput, InstrumentKind, InstrumentSchedule,
    InstrumentScheduleRow, depreciation_amount, instrument_schedule, monthly_date,
};
pub use crate::domain::invoice_lines::{
    InvoiceLineInput, InvoiceLineResult, InvoiceLinesResult, calculate_invoice_line,
    calculate_invoice_lines,
};
pub use crate::domain::journal::{
    JournalAmounts, JournalError, JournalLineInput, PreparedJournalLine, convert_at_fx,
    functional_fx_micros, journal_minor, prepare_journal_amounts,
};
pub use crate::domain::money::{FinancePolicyError, decimal_to_units, half_away, units_to_decimal};

pub mod inventory_consumption;

pub mod journal_review_wire;

pub mod journal_detail;

pub mod journal_workspace;

pub mod parts_draft;

pub mod journal_settlement;

pub mod field_service_customer;

pub mod journal_create_wire;
pub mod manual_draft_edit;
pub mod manual_draft_provenance;

pub mod field_service_completion;

pub mod field_service_agreement_money;

pub mod field_service_billing;

pub mod field_service_invoice_read;

pub mod field_service_workspace;

pub mod field_service_detail;

pub mod service_parts_posting;
pub mod service_parts_prerequisites;

pub mod initial_count_finance;
pub mod stock_master_money;

pub use crate::domain::service_customer_preparation::{
    ServiceCustomerInput, ServiceCustomerParty, ServiceCustomerResult,
};

pub mod field_outbox;

pub mod service_invoice_posting;

pub mod service_receipt;

pub mod service_no_charge;

pub mod field_journal_evidence;

pub mod service_package_settlement;

pub mod journal_list;

pub mod periods_list;

pub mod periods_list_http;

pub mod finance_due_workspace;

pub mod finance_due_workspace_http;

pub mod payments_list_http;

pub mod charts_list_http;

pub mod finance_aging_http;

pub mod company_tools_list;

pub mod company_tools_list_http;

pub mod accounting_profiles_command;

pub mod accounting_profiles_command_http;

pub mod accounting_profiles_list;

pub mod accounting_profiles_list_http;

pub mod financial_events_http;

pub mod finance_book_workspace;

pub mod finance_book_workspace_http;

pub mod finance_engine_workspace;

pub mod finance_engine_workspace_http;

pub mod finance_tax_identity_command;
pub mod finance_starter_command;
pub mod finance_starter_command_http;
pub mod finance_tax_identity_command_http;
pub mod finance_tax_workspace;

pub mod finance_tax_workspace_http;

pub mod finance_company_workspace;

pub mod finance_company_workspace_http;

pub mod finance_group_edition_workspace;

pub mod finance_group_edition_workspace_http;

pub mod finance_refund_export_recovery;

pub mod finance_refund_export_recovery_http;

pub mod finance_refund_command;
pub mod finance_refund_command_http;
pub mod finance_refund_workspace;

pub mod finance_refund_workspace_http;

pub mod finance_ops_workspace;

pub mod finance_ops_workspace_http;

pub mod finance_calculation_run_detail;

pub mod finance_calculation_run_detail_http;

pub mod finance_bank_match_command;

pub mod finance_bank_match_command_http;

pub mod finance_consolidation_command;
pub mod finance_consolidation_command_http;
pub mod finance_collection_command;
pub mod finance_configuration_command;
pub mod finance_configuration_command_http;
pub mod finance_payment_export_stub_http;
pub mod finance_payment_export;
pub mod finance_payment_export_http;
pub mod finance_invoice_command;
pub mod finance_invoice_command_http;
pub mod finance_payment_command;
pub mod finance_payment_command_http;
pub mod finance_thai_document_command;
pub mod finance_thai_document_command_http;
pub mod finance_withholding_command;
pub mod finance_withholding_command_http;
pub mod finance_tax_register_command;
pub mod finance_tax_register_command_http;
pub mod finance_expense_setup_command;
pub mod finance_expense_setup_command_http;
pub mod finance_ai_command;
pub mod finance_ai_command_http;
pub mod finance_expense_mapping_command;
pub mod finance_expense_mapping_command_http;
pub mod finance_ai_loop;

pub mod finance_collection_command_http;

pub mod finance_report_http;

pub mod finance_today_http;

pub mod finance_money_http;
pub mod front_finance;

pub mod finance_chart_accounts_backend;
pub mod finance_chart_accounts_http;
pub mod native_r3_posting_prereq;

/// Finance owner WHERE port for the native Records Search read. Composition
/// supplies the actor CTE and Company scope; this module carries no binds.
pub mod records_search_policy {
    pub use crate::adapters::records_search_policy::records_search_finance_predicate;
}

pub mod sales_invoice_list;

pub mod sales_invoice_create;

pub mod finance_expansion_work;
pub mod other_flow_work;
pub mod refund_work;
pub mod supplier_batch_work;
pub mod receivable_post;
pub mod receivable_post_http;
pub mod supplier_bill;
pub mod supplier_bill_attachment_source;
pub mod supplier_bill_work;

pub mod sales_defaults;

pub mod sales_receipts;

pub mod sales_receipts_list;

pub mod sales_receipts_list_http;

pub mod sales_workspace;

pub mod sales_workspace_http;

pub mod sales_invoice_edit;

pub mod attachment_command_boundary;
pub mod attachment_purchase_scopes;
pub mod document_history;
pub mod finance_invoice_read;
pub mod finance_invoice_by_id_http;
pub mod invoice_evidence_guard;
pub mod invoice_flow;
pub mod invoice_payment_flow;
pub mod invoice_payment_owner;
pub mod flow_verdict;
pub mod journal_flow_guard;

pub mod finance_setup;

pub mod finance_reports;

pub mod finance_opening;

pub mod generic_payment;
pub mod payment_correction;

pub mod bank_reconciliation;
pub mod bank_workspace;
pub mod downstream_reads;

pub mod company_money;
pub mod company_money_http;
pub mod expansion_close_http;
pub mod expense_settlement;
pub mod period_close;

pub mod pos_journal;
pub mod pos_sources;

pub mod revenue_recognition;

pub mod supplier_batch;

pub mod commerce_reservation_party;

pub mod finance_deferred_effects;
pub mod pms_entry_money;
pub mod pms_import_opening;
pub mod pms_money_capture;
pub mod portal_commerce_locks;

/// Consolidated finance catch-all contract: exhaustive branch
/// classifier (`domain`) and precedence-gated dispatch (`application`)
/// for `/finance/{...path}`. Composition binds each served action to
/// its owner implementation; unserved branches fail closed.
pub mod finance_catchall {
    pub use crate::application::finance_catchall::{
        Resolved, resolve_get, resolve_post, transport_miss_error, unserved_error,
    };
    pub use crate::domain::finance_catchall::{
        Action, CatchAllError, Classification, Disposition, GetQuery, classify_get, classify_post,
        idempotency_key_required, not_found, origin_forbidden,
    };
}

pub mod finance_actor_context;
pub mod finance_owner_write;
pub mod finance_owner_write_adapter;
pub mod finance_owner_write_application;
pub mod finance_owner_write_http;
pub mod finance_owner_write_postgres;
pub mod finance_plan_execute;
pub mod finance_root_aggregate;
pub mod hospitality_tax_documents;
pub mod native_finance_lock_sql;
pub mod native_finance_read;
pub mod native_lane_1;
pub mod native_lane_2;
pub mod native_lane_3;
pub mod native_lane_4;
pub mod native_lane_5;
pub mod native_lane_6;
pub mod native_lane_7;
pub mod native_r3_hospitality_tax_documents;

pub mod pos_setup;
pub mod pos_startup_prerequisites;

pub mod assistant_quota_sql;
pub mod finance_accrual_command;
pub mod finance_accrual_command_http;
pub mod finance_accrual_workspace;
pub mod finance_accrual_workspace_http;
pub mod finance_asset_command;
pub mod finance_asset_command_http;
pub mod finance_asset_policy_workspace;
pub mod finance_asset_policy_workspace_http;
pub mod finance_book_adjustment_workspace;
pub mod finance_book_adjustment_workspace_http;
pub mod finance_business_contract_workspace;
pub mod finance_business_contract_workspace_http;
pub mod finance_instrument_workspace;
pub mod finance_instrument_workspace_http;
pub mod finance_intercompany_workspace;
pub mod finance_intercompany_workspace_http;
pub mod finance_withholding_month_workspace;
pub mod finance_withholding_month_workspace_http;
pub mod finance_export_workspace;
pub mod finance_export_workspace_http;
pub mod intercompany_command;
pub mod intercompany_command_http;
pub mod company_tool_set;
pub mod company_tool_set_http;
pub mod dimension_create;
pub mod dimension_create_http;
pub mod finance_acquisition_edition_command;
pub mod finance_acquisition_edition_command_http;
pub mod finance_asset_policy_command;
pub mod finance_asset_policy_command_http;
pub mod finance_billing_correction_command;
pub mod finance_billing_correction_command_http;
pub mod finance_book_adjustment_command;
pub mod finance_book_adjustment_command_http;
pub mod finance_book_rule_command;
pub mod finance_book_rule_command_http;
pub mod finance_business_contract_command;
pub mod finance_business_contract_command_http;
pub mod finance_calculation_run_command;
pub mod finance_calculation_run_command_http;
pub mod finance_fx_revaluation_command;
pub mod finance_fx_revaluation_command_http;
pub mod finance_group_edition_command;
pub mod finance_group_edition_command_http;
pub mod finance_instrument_command;
pub mod finance_instrument_command_http;
pub mod finance_ownership_edition_command;
pub mod finance_ownership_edition_command_http;
pub mod finance_period_close_check_command;
pub mod finance_period_close_check_command_http;
pub mod finance_plan_command;
pub mod finance_plan_command_http;
pub mod finance_recognition_command;
pub mod finance_recognition_command_http;
pub mod finance_statement_package;
pub mod finance_statement_package_http;
pub mod finance_year_closing_command;
pub mod finance_year_closing_command_http;
pub mod finance_zero_usage_bill_command;
pub mod finance_zero_usage_bill_command_http;
