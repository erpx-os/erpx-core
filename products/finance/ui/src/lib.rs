pub mod port;
pub mod receipt_route;
pub mod screens;

pub use receipt_route::{
    ReceiptRoute, ReceiptRouteError, ReceiptRouteForm, ReceiptRoutePolicy,
};

pub use port::{
    Access, AccountRef, AccountingProfile, AccountingProfilePrepareInput,
    AccountingProfileWorkspace, AccrualAccount, AccrualRun, AccrualSchedule, AccrualScheduleInput,
    AccrualWorkspace, ApprovedRefund, AssetBook, AssetBookTerms, AssetPolicy, AssetPolicyBasis,
    AssetPolicyBasisBook, AssetPolicyBookInput, AssetPolicyContent, AssetPolicyPrepareInput,
    AssetPolicyReversalInput, AssetPolicyRun, AssetPolicyRunBook, AssetPolicyRunInput,
    AssetPolicyRunResult, AssetPolicyWorkspace, AssetRef, BankMatch, BankPage, BankTransaction,
    BookAccount,
    BookAdjustment, BookAdjustmentLineInput, BookAdjustmentPage, BookAdjustmentPrepareInput,
    BookChart, BookMapping, BookOpeningRow, BookPeriod, BookRule, BookRuleMappingInput,
    BookRulePrepareInput, BookWorkspace, CalcCount, CalcDetail, CalcEvent, CalcLabel, CalcRun,
    ChartRef, CloseReconciliation, CreatedAccrual, CreatedDimension, CreatedExpense, CreatedJournal,
    CreatedPeriod, CreatedStarter, DecidedAccountingProfile, DecidedAccrual, DecidedAssetPolicy,
    DecidedAssetPolicyRun, DecidedBookAdjustment,
    DecidedBookRule, DecidedCalc,
    DecidedDueDraft, DecidedExpense, DecidedPayment, DecidedYearClosing, DimensionCreateInput,
    ExpenseSetupAccount, ExpenseSetupChart, ExpenseSetupPeriod, ExpenseSetupRate,
    ExpenseSetupWorkspace,
    DimensionDefinition, DimensionValue, DimensionValueInput, DueDraft, DueDraftPage,
    DueDraftScheduleInput, EditedJournal, EngineWorkspace, ExpenseCreateInput, FinanceError, FinancePort,
    HttpFinancePort, Invoice,
    InvoiceDetail, InvoicePage, Journal, JournalDetail, JournalDraftInput, JournalLine,
    ReceivableAgingBucketPage, ReceivableAgingBucketRow,
    PayableAgingBucketPage, PayableAgingBucketRow,
    JournalLineDraft, JournalPage, AllocatedPayment, Payment, PaymentAllocation, PaymentCandidate, ReversedPayment,
    PaymentCreateInput, PaymentDetail, PaymentPage, PeriodClosePeriod, PeriodCloseReadiness,
    PeriodCloseResult, PeriodCloseWorkspace,
    FinancialReport, ReportBalanceSheet, ReportProfitAndLoss, DownloadedStatementPackage,
    ExportedStatementPackage,
    StatementPackage, Today,
    TodayAmount, TodayAttention, TrialBalanceRow,
    PeriodCreateInput, PeriodPage, PeriodRef, PostedAccrualRun, PostedJournal,
    ConfirmedRefund, CreatedPayment, DecidedFixedAsset, DecidedFixedDisposal,
    DecidedInstrument, DepreciatedFixedAsset, ExceptedRefund, FixedAsset, FixedAssetActivateInput,
    InstrumentAccount, InstrumentBank, InstrumentContent, InstrumentEdition,
    InstrumentPeriod, InstrumentPrepareInput, InstrumentReverseInput, InstrumentRun,
    InstrumentRunPrepareInput, InstrumentRunResult, InstrumentSchedule,
    InstrumentScheduleRow, InstrumentWorkspace, PreparedInstrument, PreparedInstrumentRun,
    DecidedTax, ExportedTaxPackage, PreparedTaxCorrection, PreparedTaxEntry,
    PreparedTaxPackage, TaxCandidate, TaxCorrection, TaxCorrectionDetail,
    TaxCorrectionEntry, TaxCorrectionPrepareInput, TaxEntry, TaxEntryDetail,
    TaxEntryPrepareInput, TaxEvidence, TaxFilingInput, TaxPackage, TaxPackageDetail,
    BusinessBill, BusinessBillCorrectionInput, BusinessBillInput, BusinessBillRevisionInput,
    BusinessBillingFields, BusinessContract, BusinessContractPrepareInput,
    BusinessContractWorkspace, BusinessRecognition, ContractAccount, ContractChart,
    ContractCorrection, ContractMilestoneInput, ContractObligationInput, ContractParty,
    DecidedBillingCorrection, PreparedBillingCorrection,
    ContractPeriod, ContractPricing, ContractTierInput, DecidedBusinessContract,
    PreparedBusinessBill, PreparedBusinessContract,
    CreatedSalesInvoice, IssuedSalesReceipt, SalesAccountRef, SalesChartRef,
    SalesDefaultsDecideInput, SalesDefaultsEdition, SalesDefaultsOutcome,
    SalesDefaultsPrepareInput, SalesDefaultsWorkspaceData, SalesInvoiceCreateInput, StarterCreateInput,
    SalesInvoiceLineInput, SalesInvoiceListData, SalesInvoiceRow, SalesListFilters,
    SalesMoneyRow, SalesPartyRef, SalesReceiptAllocation, SalesReceiptDetail,
    SalesReceiptExportData,
    CashForecast, CashForecastMonth, CollectionCase, CollectionInvoice,
    CollectionPage, CollectionPrepareInput, CollectionReviseInput, CollectionWorkspace,
    DecidedCollection, PreparedCollection, RevisedCollection,
    BankAutomationTxn, BankAutomationWorkspace, BankCashLine, BankCsvImportInput,
    BankCsvMapping, BankCsvMappingInput, BankMatchGroup, BankMatchGroupBank,
    BankMatchGroupLine, BankMatchGroupInput, BankMatchGroupRecordData, BankMatchSuggestion,
    CreatedBankCsvMapping,
    DecidedBankMatchGroup, ImportedBankCsv, ProposedBankMatchGroup,
    bank_csv_import_body, bank_csv_import_key, bank_csv_mapping_body, bank_csv_mapping_key,
    bank_match_decide_key, bank_match_decision_body, bank_match_group_body,
    bank_match_propose_key, validate_bank_csv_import, validate_bank_csv_mapping,
    validate_bank_match_decision, validate_bank_match_group,
    TaxPackageEvent, TaxPackagePrepareInput, TaxProfile, TaxReconciliation,
    TaxReconciliationRow, TaxResultFacts, TaxWorkspace,
    ReversedInstrument,
    FixedAssetCreateInput, FixedAssetDepreciateInput, FixedAssetDetail, FixedAssetDisposal,
    FixedAssetDisposalInput, FixedAssetEditInput, FixedAssetEvent,
    FixedAssetDepreciation, FixedAssetPage, PreparedFixedDisposal, WrittenFixedAsset,
    PreparedAccountingProfile, PreparedAccrualRun, PreparedAssetPolicy, PreparedAssetPolicyRun,
    PreparedBookAdjustment,
    PreparedBookRule, PreparedRefundInstruction, PreparedYearClosing, Reconciled, Refund,
    RefundAccountRef, RefundConfirmContext, RefundDetail, RefundExport, RefundExportItem,
    RefundInstruction, RefundInstructionInput, RefundPage,
    RefundPayoutContext, ReversedAssetPolicyRun, ReversedBookAdjustment,
    ReversedJournal, ScheduledDueDraft, Voided, YearClosing, YearClosingAccount,
    YearClosingPrepareInput, YearClosingWorkspace, asset_decision_body, asset_decision_key,
    asset_policy_action, asset_prepare_body, asset_prepare_key, asset_reverse_body,
    asset_reverse_key, asset_run_action, asset_run_decide_key, asset_run_prepare_body,
    asset_run_prepare_key, calc_action, calc_decision_body, calc_decision_key,
    tax_correction_body, tax_correction_decision_key, tax_correction_prepare_key,
    tax_entry_body, tax_entry_decision_key, tax_entry_prepare_key, tax_filing_body,
    tax_month_ok, tax_package_approve_key, tax_package_body, tax_package_export_key,
    tax_package_file_key, tax_package_prepare_key, tax_package_supersede_key,
    tax_review_body, validate_tax_correction, validate_tax_entry, validate_tax_filing,
    validate_tax_package, validate_tax_review,
    instrument_decision_body, instrument_decision_key, instrument_money_minor,
    instrument_prepare_body, instrument_prepare_key, instrument_reverse_body,
    instrument_reverse_key, instrument_run_body, instrument_run_decision_key,
    instrument_run_prepare_key, validate_instrument_decision, validate_instrument_prepare,
    validate_instrument_reverse, validate_instrument_run,
    expense_create_body, expense_decide_body, expense_decide_key, fixed_asset_activate_body,
    fixed_asset_activate_key, fixed_asset_cancel_key,
    fixed_asset_create_body, fixed_asset_create_key, fixed_asset_decision_body,
    fixed_asset_depreciate_body, fixed_asset_depreciate_key, fixed_asset_disposal_body,
    fixed_asset_edit_body, fixed_asset_edit_key, fixed_disposal_decision_key,
    fixed_disposal_prepare_key, payment_create_amount_minor, payment_create_body, payment_reverse_body, payment_reverse_command_key,
    payment_create_key, period_action,
    period_cancel_body, period_create_body, period_create_key, period_decision_key,
    starter_create_body, starter_create_key,
    PROFILE_DEPRECIATION_POLICY, PROFILE_INVENTORY_POLICY, PROFILE_STANDARD, PROFILE_TAX_BASIS,
    period_proof_body, profile_action, profile_decision_body, profile_decision_key,
    profile_prepare_body, profile_prepare_key, refund_confirm_body, refund_confirm_key,
    refund_exception_body,
    refund_exception_key, refund_export_body, refund_export_key, validate_asset_decision,
    validate_asset_prepare, validate_asset_reverse,
    validate_asset_run_prepare, validate_calc_decision, validate_expense_create, validate_expense_decide, validate_fixed_asset_activate,
    validate_fixed_asset_create, validate_fixed_asset_decision,
    validate_fixed_asset_depreciate, validate_fixed_asset_disposal, validate_fixed_asset_edit,
    validate_payment_create, validate_payment_reverse,
    validate_period_cancel,
    validate_period_create, validate_period_proof, validate_profile_decision,
    validate_profile_prepare, validate_refund_confirm,
    validate_refund_exception, validate_refund_export,
    collection_decision_body, collection_decision_key, collection_prepare_body,
    collection_prepare_key, collection_revise_body, collection_revise_key,
    validate_collection_decision, validate_collection_prepare, validate_collection_revise,
    business_bill_body, business_contract_bill_key, business_contract_decision_key,
    business_contract_prepare_body, business_contract_prepare_key, contract_csv_rows,
    parse_contract_dimensions, parse_contract_obligations, parse_contract_tiers,
    validate_business_bill, validate_business_contract_prepare,
    billing_correction_decision_body, billing_correction_decision_key,
    business_bill_correction_body, business_bill_correction_key, business_bill_revision_body,
    business_bill_revision_key, sales_defaults_decide_body, sales_defaults_decision_key,
    sales_defaults_prepare_body, sales_defaults_prepare_key, sales_invoice_create_body,
    sales_invoice_create_key, sales_receipt_issue_key, validate_business_bill_correction,
    validate_business_bill_revision, validate_sales_defaults_decide,
    validate_sales_defaults_prepare, validate_sales_invoice_create, validate_starter_create,
};
pub use screens::{
    AccountingProfiles, AccrualRunRecord, AccrualRunRecordSection, AccrualScheduleRecord,
    AccrualScheduleRecordSection, Accruals, AssetBookForm, AssetDecisionDraft, AssetPolicies,
    AssetPolicyPrepareDraft, AssetPolicyRecordSection,
    AssetReverseDraft, AssetRunPrepareDraft, BankReconciliation, BookAdjustments, BookMappings,
    CalcDecisionDraft, CalculationRunRecord, CalculationRunRecordPane, CalculationRunRecordPaneSection,
    CalculationRunRecordSection, DueDrafts, Engines, FinanceAccountDetail, FinanceAccountRecord,
    FinanceAccountRecordPane, FinanceAccountRecordPaneSection, FinanceAccountRecordSection,
    FinanceApp, FinanceHome, FinanceTab, InvoiceList,
    InvoiceRecord, InvoiceRecordPane, InvoiceRecordPaneSection, InvoiceRecordSection,
    JournalCreate, JournalList, JournalRecord, JournalRecordPane, JournalRecordPaneSection,
    JournalRecordSection, PaymentList, PaymentRecord, PaymentRecordPane, PaymentRecordPaneSection,
    PaymentRecordSection, record_section, EmptyRecordPane,
    PaymentCreateDraft, Periods, ProfileDecisionDraft, ProfilePrepareDraft, RefundConfirmDraft,
    SalesReceiptIssueDraft, StarterCreateDraft,
    RefundExceptionDraft, RefundExportDraft, RefundList,
    FixedActivateDraft, FixedAssetRecord, FixedAssets, FixedCancelDraft, FixedCreateDraft,
    FixedDepreciateDraft, FixedDisposalDecisionDraft, FixedDisposalPrepareDraft, FixedEditDraft,
    InstrumentDecideDraft, InstrumentPrepareDraft, InstrumentRecord, InstrumentReverseDraft,
    TaxCorrectionDecideDraft, TaxCorrectionPrepareDraft, TaxCorrectionRecord,
    TaxCorrections, TaxEntries, TaxEntryDecideDraft, TaxEntryPrepareDraft,
    TaxEntryRecord, TaxFilingDraft, TaxPackageActionDraft, TaxPackagePrepareDraft,
    TaxPackageRecord, TaxPackages, TaxRegister,
    BusinessBillRecord, CashForecastRecord, CollectionCaseRecord, Collections, ContractRecord,
    SalesReceiptRecord,
    AssetPolicyRunRecord, AssetPolicyRunRecordPane, AssetPolicyRunRecordPaneSection,
    AssetPolicyRunRecordSection, ConsolidationEliminationRecord,
    ConsolidationEliminationRecordPane, ConsolidationEliminationRecordPaneSection,
    ConsolidationEliminationRecordSection, GroupPairRecord, GroupPairRecordPane,
    GroupPairRecordPaneSection, GroupPairRecordSection, IntercompanyRecord,
    IntercompanyRecordPane, IntercompanyRecordPaneSection, IntercompanyRecordSection,
    GROUP_PAIR_UNAVAILABLE, asset_policy_run_denied_note, asset_policy_run_duplicate_note,
    asset_policy_run_is, consolidation_elimination_denied_note,
    consolidation_elimination_duplicate_note, consolidation_elimination_is,
    group_pair_denied_note, group_pair_id, intercompany_denied_note, intercompany_for,
    intercompany_is,
    Accounts, Contracts, ExpenseSetup, GroupEditions, GroupFinance, Reports, Sales, SalesNew,
    SalesSettings, Setup, ThaiTax, Today as TodayScreen,
    ExpenseNew, ExpenseNewDraft, ExpenseRecord, ExpenseRecordPane, ExpenseRecordPaneSection,
    ExpenseRecordSection, EXPENSE_NEW_UNAVAILABLE, ExpenseDecideDraft, build_expense_decide,
    build_expense_new, can_create_expense, can_decide_expense, create_expense_new,
    expense_decide_denied_note, expense_new_denied_note, expense_new_input, expense_new_key,
    EXPENSE_DECIDE_NOT_SUBMITTED, load_expense_access,
    account_row, account_rows, report_dates_line, report_trial_row, report_trial_rows, today_role_line,
    today_row, today_rows,
    statement_download_matches, statement_download_script, statement_export_can_export,
    statement_export_matches,
    statement_package_row, statement_package_rows,
    InstrumentRunDecideDraft, InstrumentRunPrepareDraft, InstrumentRunRecord, Instruments,
    RefundRecord, RefundRecordPane, RefundRecordPaneSection, RefundRecordSection, YearClosings,
    asset_book_forms, asset_book_name,
    asset_label, asset_method_label, asset_policy_decide_note, asset_policy_decision_notice,
    asset_policy_row, asset_prepare_notice, asset_reverse_note, asset_reverse_notice,
    asset_run_decide_note, asset_run_decision_notice, asset_run_prepare_notice, asset_run_row,
    asset_service_month, asset_summary, asset_write_note, books_for_asset,
    build_asset_policy_decision, build_asset_prepare, build_asset_reverse,
    build_asset_run_decision, build_asset_run_prepare, build_calc_decision, build_profile_decision,
    build_tax_correction_decide, build_tax_correction_prepare, build_tax_entry_decide,
    build_tax_entry_prepare, build_tax_filing, build_tax_package_action,
    build_tax_package_prepare,
    build_instrument_decide, build_instrument_prepare, build_instrument_reverse,
    build_instrument_run_decide, build_instrument_run_prepare,
    build_fixed_activate, build_fixed_cancel, build_fixed_create, build_fixed_depreciate,
    build_fixed_disposal_decision, build_fixed_disposal_prepare, build_fixed_edit,
    build_payment_create, build_profile_prepare, build_refund_confirm, build_starter_create,
    build_sales_receipt_issue,
    build_refund_exception, build_refund_export, calc_count_line,
    calc_decide_basis, calc_decide_note, calc_decision_notice, calc_kind_label, calc_row,
    calc_rows, calc_source_block, calc_summary, can_decide_asset_policy, can_decide_asset_run,
    can_activate_fixed, can_cancel_fixed, can_confirm_refund, can_create_payment,
    can_issue_sales_receipt,
    can_amend_instrument, can_approve_tax_package, can_decide_calc,
    can_decide_fixed_disposal, can_decide_instrument, can_decide_tax_correction,
    can_decide_tax_entry, can_export_tax_package, can_file_tax_package,
    can_prepare_tax_correction, can_supersede_tax_package,
    can_decide_instrument_run, can_decide_profile, can_depreciate_fixed,
    can_edit_fixed, can_export_refund, can_prepare_fixed_disposal,
    can_prepare_instrument_run, can_reverse_instrument_run,
    can_record_refund_exception, can_bill_contract, can_correct_business_bill, can_create_sales_invoice,
    can_decide_billing_correction, can_decide_collection, can_decide_contract, can_decide_sales_defaults,
    can_prepare_sales_defaults, can_revise_business_bill,
    can_prepare_collection, can_prepare_contract,
    can_revise_collection,
    can_reverse_asset_run, confirm_asset_prepare, confirm_asset_record,
    confirm_asset_reverse, confirm_asset_run_prepare, confirm_calc_decision,
    confirm_fixed_activate, confirm_fixed_cancel, confirm_fixed_create,
    confirm_fixed_depreciate, confirm_fixed_disposal_decision,
    confirm_fixed_disposal_prepare, confirm_fixed_edit, confirm_instrument_decide,
    confirm_tax_correction_decide, confirm_tax_correction_prepare, confirm_tax_entry_decide,
    confirm_tax_entry_prepare, confirm_tax_filing, confirm_tax_package_action,
    confirm_tax_package_export, confirm_tax_package_prepare,
    confirm_instrument_prepare, confirm_instrument_reverse, confirm_instrument_run_decide,
    confirm_instrument_run_prepare,
    confirm_payment_create, confirm_profile_decision, confirm_profile_prepare,
    confirm_sales_receipt_issue, confirm_starter_create,
    confirm_refund_confirm, confirm_refund_exception, confirm_refund_export, finance_tab,
    finance_account_chart_found, finance_account_denied_note, finance_account_for,
    finance_account_trial_for,
    build_collection_decide, build_collection_prepare, build_collection_revise,
    BankMatchGroupRecord, BankTransactionRecord, BankTransactionRecordPane, BankTransactionRecordPaneSection,
    BankTransactionRecordSection, PreparedBankCsvImportForm, PreparedBankCsvMappingForm,
    PreparedBankMatchDecideForm, PreparedBankMatchProposeForm,
    bank_cash_line_row, bank_csv_import_receipt_notice, bank_csv_mapping_receipt_notice,
    bank_group_row, bank_match_decide_receipt_notice, bank_match_propose_receipt_notice,
    bank_suggestion_key, bank_suggestion_label, bank_txn_row, build_bank_csv_import, build_bank_csv_mapping,
    build_bank_match_decide, build_bank_match_propose, can_create_bank_mapping,
    can_decide_bank_match, can_import_bank_csv, can_propose_bank_match,
    confirm_bank_csv_import, confirm_bank_csv_mapping, confirm_bank_match_decide,
    confirm_bank_match_propose, held_bank_automation_line, uncertain_bank_automation_line,
    collection_case_is_current, collection_invoice_row, forecast_invoice_label,
    forecast_month_row, held_collection_line, uncertain_collection_line,
    confirm_collection_decide, confirm_collection_prepare, confirm_collection_revise,
    build_contract_bill, build_contract_decide, build_contract_prepare, confirm_contract_bill,
    confirm_contract_decide, confirm_contract_prepare, contract_accounts_for_chart,
    contract_bill_row, contract_chart_currency, contract_content_seed, contract_is_current,
    contract_recognition_row, contract_row, held_contract_line, uncertain_contract_line,
    build_business_bill_correction, build_business_bill_revision, build_billing_correction_decide,
    build_sales_defaults_decide, build_sales_defaults_prepare, build_sales_invoice_create,
    billing_correction_decide_notice, billing_correction_line, confirm_business_bill_correction,
    confirm_business_bill_revision, confirm_sales_defaults_decide, confirm_sales_defaults_prepare,
    confirm_sales_invoice_create, parse_percent_bps, sales_defaults_accounts_for_chart,
    sales_defaults_edition_line, sales_invoice_row_line, sales_received_line, sales_summary_line,
    usable_sales_default, held_sales_line, uncertain_sales_line, corrections_for_bill,
    sales_invoice_receipt_notice, sales_defaults_prepare_receipt_notice,
    sales_receipt_issue_notice, sales_receipt_issue_note, starter_create_notice,
    sales_defaults_decide_receipt_notice, business_bill_revision_receipt_notice,
    business_bill_correction_receipt_notice, SalesLineForm,
    collection_decide_receipt_notice, collection_prepare_receipt_notice,
    collection_revise_receipt_notice, contract_bill_receipt_notice,
    contract_decide_receipt_notice, contract_prepare_receipt_notice,
    parse_asset_dimensions, profile_chart_candidates, profile_decide_note, profile_decision_notice,
    profile_prepare_notice, profile_row, profile_rows, profile_summary, profile_write_note,
    pay_create_note, payment_create_notice, payment_kind_label, refund_bank_block,
    refund_bank_label, refund_confirm_candidates,
    refund_confirm_notice, refund_confirm_note, refund_exception_note,
    refund_exception_notice, refund_exception_outcome_label, refund_exception_outcomes,
    refund_export_notice, refund_export_note, fixed_activate_basis, fixed_activate_note,
    fixed_activate_notice, fixed_book_value_minor, fixed_cancel_basis, fixed_cancel_note,
    fixed_cancel_notice, fixed_create_notice, fixed_depreciate_basis, fixed_depreciate_note,
    fixed_depreciate_notice, fixed_disposal_basis, fixed_disposal_decide_basis,
    fixed_disposal_decide_note, fixed_disposal_decision_notice, fixed_disposal_note,
    fixed_disposal_prepare_notice, fixed_display_status, fixed_edit_basis, fixed_edit_note,
    fixed_edit_notice, fixed_has_draft_disposal, fixed_month_ordinal, fixed_next_month,
    fixed_row, fixed_rows, fixed_summary, fixed_write_note, instrument_accounts,
    instrument_amend_basis, instrument_amend_note, instrument_bank_credits,
    instrument_bank_debits, instrument_chart_currency, instrument_chart_options,
    instrument_decide_basis, instrument_decide_note, instrument_decide_notice,
    instrument_dimensions_text, instrument_parse_dimensions, instrument_prepare_notice,
    instrument_reverse_basis, instrument_reverse_note, instrument_reverse_notice,
    instrument_row, instrument_rows, instrument_run_basis, instrument_run_decide_basis,
    instrument_run_decide_note, instrument_run_decide_notice, instrument_run_note,
    instrument_run_prepare_notice, instrument_summary, instrument_write_note,
    tax_correction_decide_basis, tax_correction_decide_note, tax_correction_decide_notice,
    tax_correction_prepare_basis, tax_correction_prepare_note, tax_correction_prepare_notice,
    tax_entry_decide_basis, tax_entry_decide_note, tax_entry_decide_notice,
    tax_entry_prepare_notice, tax_entry_row, tax_entry_rows, tax_filing_notice,
    tax_package_action_notice, tax_package_approve_basis, tax_package_approve_note,
    tax_package_export_note, tax_package_export_notice, tax_package_prepare_notice,
    tax_package_supersede_note, tax_percent_bps, tax_reconciliation_ready,
    tax_summary, tax_treatment_label, tax_treatments_for, tax_write_note,
};

use std::sync::Arc;

use dioxus::prelude::*;

pub const FINANCE_ROOT_CONTENT_ID: &str = "finance-workspace-content";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinanceRootGate {
    Loading,
    Open,
    SignInRequired,
    Forbidden,
    Unavailable,
}

pub fn finance_root_gate<T>(probe: Option<&Result<T, FinanceError>>) -> FinanceRootGate {
    match probe {
        None => FinanceRootGate::Loading,
        Some(Ok(_)) => FinanceRootGate::Open,
        Some(Err(FinanceError::Unauthorized)) => FinanceRootGate::SignInRequired,
        Some(Err(FinanceError::Forbidden(_))) => FinanceRootGate::Forbidden,
        Some(Err(_)) => FinanceRootGate::Unavailable,
    }
}

#[derive(Clone)]
struct RootPort(Arc<dyn FinancePort>);

impl PartialEq for RootPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[allow(non_snake_case)]
pub fn FinanceRoot(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = screens::ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            FinanceRootBodyView { port: RootPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn FinanceRootBodyView(port: RootPort, holding_slug: String) -> Element {
    FinanceRootBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn FinanceRootBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let probe_port = port.clone();
    let probe = use_resource(move || {
        let p = probe_port.clone();
        async move { p.get_today().await }
    });
    let got = probe.read();
    let gate = finance_root_gate((*got).as_ref());
    drop(got);
    match gate {
        FinanceRootGate::Loading => rsx! {
            main { id: FINANCE_ROOT_CONTENT_ID, tabindex: "-1",
                section { class: "fin-card", aria_label: "Finance loading",
                    p { class: "fin-muted", "Loading Finance…" }
                }
            }
        },
        FinanceRootGate::SignInRequired => rsx! {
            main { id: FINANCE_ROOT_CONTENT_ID, tabindex: "-1",
                section { class: "fin-card", aria_label: "Finance sign in required",
                    h2 { class: "fin-h2", "Sign in required" }
                    p { class: "fin-muted", "Sign in and choose a company workspace to open Finance." }
                }
            }
        },
        FinanceRootGate::Forbidden => rsx! {
            main { id: FINANCE_ROOT_CONTENT_ID, tabindex: "-1",
                section { class: "fin-card", aria_label: "Finance access forbidden",
                    h2 { class: "fin-h2", "Forbidden" }
                    p { class: "fin-muted", "You are not authorized for this holding finance workspace." }
                }
            }
        },
        FinanceRootGate::Unavailable => rsx! {
            main { id: FINANCE_ROOT_CONTENT_ID, tabindex: "-1",
                section { class: "fin-card", aria_label: "Finance unavailable",
                    h2 { class: "fin-h2", "Finance unavailable" }
                    p { class: "fin-muted", "Finance data is unavailable right now. Try again later." }
                }
            }
        },
        FinanceRootGate::Open => rsx! {
            div {
                a { class: "skip-link", href: format!("#{}", FINANCE_ROOT_CONTENT_ID), "Skip to finance content" }
                main { id: FINANCE_ROOT_CONTENT_ID, tabindex: "-1",
                    { FinanceApp(port, holding_slug) }
                }
            }
        },
    }
}

#[cfg(test)]
mod root_tests {
    use super::*;
    use crate::port::{Fut, Invoice, InvoicePage, Journal, JournalPage, Today};
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
    use dioxus::prelude::{Element, Props};

    struct RootFake {
        denied: bool,
        down: bool,
    }

    impl FinancePort for RootFake {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Invoice>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_today<'a>(&'a self) -> Fut<'a, Today> {
            if self.denied {
                Box::pin(async move { Err(FinanceError::Unauthorized) })
            } else if self.down {
                Box::pin(async move {
                    Err(FinanceError::Unavailable(
                        "today is not available on this connection".to_owned(),
                    ))
                })
            } else {
                Box::pin(async move {
                    Ok(Today {
                        can_approve: false,
                        can_pay: false,
                        can_prepare: false,
                        currency: None,
                        total_attention: 0,
                        attention: Vec::new(),
                    })
                })
            }
        }
    }

    #[derive(Clone)]
    struct TestPort(Arc<dyn FinancePort>);

    impl PartialEq for TestPort {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct RootProps {
        port: TestPort,
        slug: String,
    }

    fn root(props: RootProps) -> Element {
        FinanceRoot(props.port.0.clone(), props.slug)
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render_root(denied: bool, down: bool) -> Vec<String> {
        let port: Arc<dyn FinancePort> = Arc::new(RootFake { denied, down });
        let mut dom = VirtualDom::new_with_props(
            root,
            RootProps {
                port: TestPort(port),
                slug: "acme".to_owned(),
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn root_gate_opens_only_on_ok_probe() {
        let ok: Result<i32, FinanceError> = Ok(1);
        assert_eq!(finance_root_gate(Some(&ok)), FinanceRootGate::Open);
        assert_eq!(
            finance_root_gate(None::<&Result<i32, FinanceError>>),
            FinanceRootGate::Loading
        );
        for (error, want) in [
            (FinanceError::Unauthorized, FinanceRootGate::SignInRequired),
            (
                FinanceError::Forbidden("no".to_owned()),
                FinanceRootGate::Forbidden,
            ),
            (
                FinanceError::Unavailable("down".to_owned()),
                FinanceRootGate::Unavailable,
            ),
            (FinanceError::NotFound, FinanceRootGate::Unavailable),
            (
                FinanceError::Invalid("bad".to_owned()),
                FinanceRootGate::Unavailable,
            ),
            (
                FinanceError::Conflict("stale".to_owned()),
                FinanceRootGate::Unavailable,
            ),
        ] {
            let result: Result<i32, FinanceError> = Err(error);
            assert_eq!(finance_root_gate(Some(&result)), want);
        }
    }

    #[test]
    fn root_renders_landmarks_and_shell_when_authorized() {
        let texts = render_root(false, false);
        assert!(
            texts.iter().any(|text| text.contains(FINANCE_ROOT_CONTENT_ID)),
            "main landmark id missing"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.contains("Skip to finance content")),
            "skip link missing"
        );
        assert!(
            texts.iter().any(|text| text.contains("fx-fin-tab-0")),
            "shared FinanceApp shell missing"
        );
    }

    #[test]
    fn root_renders_no_shell_when_unauthorized() {
        let texts = render_root(true, false);
        assert!(
            texts.iter().any(|text| text.contains("Sign in required")),
            "sign-in boundary missing"
        );
        assert!(
            !texts.iter().any(|text| text.contains("fx-fin-tab-0")),
            "finance shell leaked before access"
        );
    }

    #[test]
    fn root_renders_no_shell_when_unavailable() {
        let texts = render_root(false, true);
        assert!(
            texts.iter().any(|text| text.contains("Finance unavailable")),
            "unavailable boundary missing"
        );
        assert!(
            !texts.iter().any(|text| text.contains("fx-fin-tab-0")),
            "finance shell leaked while unavailable"
        );
    }

    #[test]
    fn root_reexports_exit_next_map_records() {
        let _: for<'a> fn(
            &'a crate::port::GroupFinanceWorkspace,
            &'a str,
        ) -> Option<&'a crate::port::IntercompanyTransaction> = intercompany_for;
        let _ = (
            AssetPolicyRunRecord,
            AssetPolicyRunRecordPane,
            AssetPolicyRunRecordPaneSection,
            AssetPolicyRunRecordSection,
            ConsolidationEliminationRecord,
            ConsolidationEliminationRecordPane,
            ConsolidationEliminationRecordPaneSection,
            ConsolidationEliminationRecordSection,
            GroupPairRecord,
            GroupPairRecordPane,
            GroupPairRecordPaneSection,
            GroupPairRecordSection,
            IntercompanyRecord,
            IntercompanyRecordPane,
            IntercompanyRecordPaneSection,
            IntercompanyRecordSection,
            GROUP_PAIR_UNAVAILABLE,
            asset_policy_run_denied_note,
            asset_policy_run_duplicate_note,
            asset_policy_run_is,
            consolidation_elimination_denied_note,
            consolidation_elimination_duplicate_note,
            consolidation_elimination_is,
            group_pair_denied_note,
            group_pair_id,
            intercompany_denied_note,
            intercompany_is,
        );
    }

    #[test]
    fn root_reexports_bank_match_group_record_data() {
        let group = BankMatchGroup {
            id: "g1".to_owned(),
            currency: "THB".to_owned(),
            status: "proposed".to_owned(),
            version: 1,
            proposed_by: "u1".to_owned(),
            reason: None,
            banks: Vec::new(),
            lines: Vec::new(),
        };
        let denied = BankMatchGroupRecordData {
            group: group.clone(),
            access: Access::none(),
            viewer_id: Some("u2".to_owned()),
        };
        assert!(!denied.can_read());
        assert!(!denied.can_decide("confirm", Some("u2")));
        let granted = BankMatchGroupRecordData {
            group,
            access: Access {
                read: true,
                write: false,
                approve: true,
                pay: false,
                role: None,
            },
            viewer_id: Some("u2".to_owned()),
        };
        assert!(granted.can_read());
        assert!(granted.can_decide("confirm", Some("u2")));
        assert!(!granted.can_decide("confirm", Some("u1")));
        assert!(!granted.can_decide("unknown", Some("u2")));
    }
}
