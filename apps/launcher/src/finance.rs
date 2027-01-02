use std::sync::Arc;

use crate::role_choice::{
    CHANGED, FAIL, FirstUseFail, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleList, RoleOption,
    RolePort, RoleWrap, first_use_company_remote, first_use_unselected, go, landing_path,
    pick_still_valid, role_query, roles_revoked, select_and_store_validated, selected_still_valid,
    visible_options,
};
use crate::select::{
    Gate, finance_reports_query_ok, gate, holding_scope_ok, holding_slug_ok,
};
use dioxus::prelude::*;
use erpx_finance_product_ui::{
    AccrualRunRecordSection, AccrualScheduleRecordSection, AssetPolicyRecordSection,
    BankMatchGroupRecord,
    BankReconciliation, BookMappings, BankTransactionRecord, BusinessBillRecord, CashForecastRecord,
    CollectionCaseRecord,
    BookAdjustments, CalculationRunRecordPaneSection, Collections, ContractRecord, Contracts,
    DueDrafts, Engines, ExpenseNew, ExpenseSetup,
    FinanceApp, FinanceHome, FinancePort, FinanceTab, GroupEditions, GroupFinance, Instruments,
    ThaiTax,
    InstrumentRunRecord,
    FinanceAccountRecordSection, FixedAssetRecord, FixedAssets, HttpFinancePort, InvoiceList, InvoiceRecordSection,
    JournalCreate, JournalList,
    JournalRecord,
    PaymentList, PaymentRecord, RefundList, RefundRecord, Reports, SalesNew,
    SalesReceiptRecord,
    ReceiptRoute, ReceiptRoutePolicy,
    SalesSettings, Setup, TaxCorrectionRecord, TaxPackages,
    TaxEntryRecord, TaxPackageRecord, TodayScreen, finance_tab, record_section,
};
use erpx_finance_product_ui::screens::{
    AgingBucketRecordSection, AssetPolicyRunRecordSection, BankImport, BankMatchReview,
    BankProfileRecordSection,
    BankStatementRecordSection, ConsolidationEliminationRecordSection, EmptyRecordPane,
    ExpenseRecordSection, FinanceObligationRecordSection, FinanceRecognitionRecordSection,
    FinanceReportRowRecordSection, GroupAcquisitionRecordSection, GroupEditionRecordSection,
    GroupOwnershipRecordSection, GroupPairRecordSection, GroupSourceRecordSectionWithEdition,
    InstrumentRecordSection, IntercompanyRecordSection, StatementPackageRecord, StatementSourceRecordSection,
    SalesWithTab, SupplierBatches, ThaiDocumentRecord, sales_tab_for_tail,
    supplier_batch_denied_note, today_team_row,
};
use erpx_finance_product_ui::screens::PeriodCloseRecordSection;

#[derive(Clone)]
struct Port(Arc<dyn FinancePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortScope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> PortScope {
    PortScope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Today,
    TodayWaiting,
    Invoices,
    Invoice,
    Journals,
    NewJournal,
    NewExpense,
    NewInvoice,
    Expense,
    Journal,
    Bank,
    BankImport,
    Payments,
    Payment,
    Refunds,
    Refund,
    AccrualSchedule,
    AccrualRun,
    GroupSource,
    CashForecast,
    Reports,
    Setup,
    Books,
    App,
    TaxEntry,
    TaxCorrection,
    TaxPackage,
    TaxPackages,
    StatementSource,
    BusinessBill,
    BusinessContract,
    BankMatchGroup,
    CollectionCase,
    StatementPackage,
    ThaiDocument,
    BankTransaction,
    BankMatchReview,
    BankStatement,
    Sales,
    SalesReceipt,
    SalesSettings,
    FixedAsset,
    FixedAssets,
    PeriodClose,
    AssetPolicy,
    GroupOwnership,
    FinanceAccount,
    FinanceReportRow,
    BankProfile,
    FinanceRecognition,
    FinanceObligation,
    GroupEdition,
    AgingBucket,
    Intercompany,
    ConsolidationElimination,
    GroupAcquisition,
    GroupPair,
    AssetPolicyRun,
    Instrument,
    InstrumentRun,
    CalculationRun,
    SupplierBatch,
    SupplierBatches,
    BookAdjustments,
    Engines,
    DueDrafts,
    Collections,
    Contracts,
    Instruments,
    GroupFinance,
    GroupEditions,
    ThaiTax,
    ExpenseSetup,
    RoleChoice,
    Launch,
}

impl Screen {
    fn all() -> [Screen; 74] {
        [
            Screen::Home,
            Screen::Today,
            Screen::TodayWaiting,
            Screen::Invoices,
            Screen::Invoice,
            Screen::Journals,
            Screen::NewJournal,
            Screen::NewExpense,
            Screen::Journal,
            Screen::Bank,
            Screen::BankImport,
            Screen::Payments,
            Screen::Payment,
            Screen::Refunds,
            Screen::Refund,
            Screen::AccrualSchedule,
            Screen::AccrualRun,
            Screen::GroupSource,
            Screen::CashForecast,
            Screen::Reports,
            Screen::Setup,
            Screen::App,
            Screen::TaxEntry,
            Screen::TaxCorrection,
            Screen::TaxPackage,
            Screen::TaxPackages,
            Screen::StatementSource,
            Screen::BusinessBill,
            Screen::BusinessContract,
            Screen::BankMatchGroup,
            Screen::CollectionCase,
            Screen::StatementPackage,
            Screen::ThaiDocument,
            Screen::BankTransaction,
            Screen::BankMatchReview,
            Screen::Sales,
            Screen::SalesReceipt,
            Screen::SalesSettings,
            Screen::FixedAsset,
            Screen::FixedAssets,
            Screen::PeriodClose,
            Screen::AssetPolicy,
            Screen::GroupOwnership,
            Screen::FinanceAccount,
            Screen::BankStatement,
            Screen::FinanceReportRow,
            Screen::BankProfile,
            Screen::FinanceRecognition,
            Screen::FinanceObligation,
            Screen::GroupEdition,
            Screen::SupplierBatch,
            Screen::SupplierBatches,
            Screen::AgingBucket,
            Screen::Intercompany,
            Screen::ConsolidationElimination,
            Screen::GroupAcquisition,
            Screen::GroupPair,
            Screen::AssetPolicyRun,
            Screen::Instrument,
            Screen::InstrumentRun,
            Screen::CalculationRun,
            Screen::Books,
            Screen::Expense,
            Screen::BookAdjustments,
            Screen::Engines,
            Screen::DueDrafts,
            Screen::Collections,
            Screen::Contracts,
            Screen::Instruments,
            Screen::GroupFinance,
            Screen::GroupEditions,
            Screen::ThaiTax,
            Screen::ExpenseSetup,
            Screen::NewInvoice,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "fin-home",
            Screen::Today => "fin-today",
            Screen::TodayWaiting => "fin-today-waiting",
            Screen::Invoices => "fin-invoices",
            Screen::Invoice => "fin-invoice",
            Screen::Journals => "fin-journals",
            Screen::NewJournal => "fin-new-journal",
            Screen::NewExpense => "fin-new-expense",
            Screen::Expense => "fin-expense",
            Screen::Journal => "fin-journal",
            Screen::Bank => "fin-bank",
            Screen::BankImport => "fin-bank-import",
            Screen::Payments => "fin-payments",
            Screen::Payment => "fin-payment",
            Screen::Refunds => "fin-refunds",
            Screen::Refund => "fin-refund",
            Screen::AccrualSchedule => "fin-accrual-schedule",
            Screen::AccrualRun => "fin-accrual-run",
            Screen::GroupSource => "fin-group-source",
            Screen::CashForecast => "fin-cash-forecast",
            Screen::Reports => "fin-reports",
            Screen::Setup => "fin-setup",
            Screen::Books => "fin-books",
            Screen::App => "fin-app",
            Screen::TaxEntry => "fin-tax-entry",
            Screen::TaxCorrection => "fin-tax-correction",
            Screen::TaxPackage => "fin-tax-package",
            Screen::TaxPackages => "fin-tax-packages",
            Screen::StatementSource => "fin-statement-source",
            Screen::BusinessBill => "fin-business-bill",
            Screen::BusinessContract => "fin-business-contract",
            Screen::BankMatchGroup => "fin-bank-match-group",
            Screen::CollectionCase => "fin-collection-case",
            Screen::StatementPackage => "fin-statement-package",
            Screen::ThaiDocument => "fin-thai-document",
            Screen::BankTransaction => "fin-bank-transaction",
            Screen::BankMatchReview => "fin-bank-match-review",
            Screen::BankStatement => "fin-bank-statement",
            Screen::Sales => "fin-sales",
            Screen::SalesReceipt => "fin-sales-receipt",
            Screen::SalesSettings => "fin-sales-settings",
            Screen::FixedAsset => "fin-fixed-asset",
            Screen::FixedAssets => "fin-fixed-assets",
            Screen::PeriodClose => "fin-period-close",
            Screen::AssetPolicy => "fin-asset-policy",
            Screen::GroupOwnership => "fin-group-ownership",
            Screen::FinanceAccount => "fin-finance-account",
            Screen::FinanceReportRow => "fin-finance-report-row",
            Screen::BankProfile => "fin-bank-profile",
            Screen::FinanceRecognition => "fin-finance-recognition",
            Screen::FinanceObligation => "fin-finance-obligation",
            Screen::GroupEdition => "fin-group-edition",
            Screen::SupplierBatch => "fin-supplier-batch",
            Screen::AgingBucket => "fin-aging-bucket",
            Screen::Intercompany => "fin-intercompany",
            Screen::ConsolidationElimination => "fin-consolidation-elimination",
            Screen::GroupAcquisition => "fin-group-acquisition",
            Screen::GroupPair => "fin-group-pair",
            Screen::AssetPolicyRun => "fin-asset-policy-run",
            Screen::Instrument => "fin-instrument",
            Screen::InstrumentRun => "fin-instrument-run",
            Screen::CalculationRun => "fin-calculation-run",
            Screen::SupplierBatches => "fin-supplier-batches",
            Screen::BookAdjustments => "fin-book-adjustments",
            Screen::Engines => "fin-engines",
            Screen::DueDrafts => "fin-due-drafts",
            Screen::Collections => "fin-collections",
            Screen::Contracts => "fin-contracts",
            Screen::Instruments => "fin-instruments",
            Screen::GroupFinance => "fin-group",
            Screen::GroupEditions => "fin-group-editions",
            Screen::ThaiTax => "fin-thai-tax",
            Screen::ExpenseSetup => "fin-expense-setup",
            Screen::NewInvoice => "fin-new-invoice",
            Screen::RoleChoice => "fin-role-choice",
            Screen::Launch => "fin-launch",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Today => "Today",
            Screen::TodayWaiting => "Today waiting",
            Screen::Invoices => "Invoices",
            Screen::Invoice => "Invoice",
            Screen::Journals => "Journals",
            Screen::NewJournal => "New journal",
            Screen::NewExpense => "New expense",
            Screen::Expense => "Expense",
            Screen::Journal => "Journal",
            Screen::Bank => "Bank reconciliation",
            Screen::BankImport => "Import bank statement",
            Screen::Payments => "Payments",
            Screen::Payment => "Payment",
            Screen::Refunds => "Refunds",
            Screen::Refund => "Refund",
            Screen::AccrualSchedule => "Accrual schedule",
            Screen::AccrualRun => "Accrual run",
            Screen::GroupSource => "Retained group journal",
            Screen::CashForecast => "Cash forecast",
            Screen::Reports => "Reports",
            Screen::Setup => "Setup",
            Screen::Books => "Books",
            Screen::App => "Finance app",
            Screen::TaxEntry => "Tax entry",
            Screen::TaxCorrection => "VAT correction",
            Screen::TaxPackage => "Tax package",
            Screen::TaxPackages => "Tax packages",
            Screen::StatementSource => "Statement sources",
            Screen::BusinessBill => "Business bill",
            Screen::BusinessContract => "Business contract",
            Screen::BankMatchGroup => "Bank match group",
            Screen::CollectionCase => "Collection case",
            Screen::StatementPackage => "Statement package",
            Screen::ThaiDocument => "Thai document",
            Screen::BankTransaction => "Bank transaction",
            Screen::BankMatchReview => "Review bank match",
            Screen::BankStatement => "Bank statement",
            Screen::Sales => "Sales & collections",
            Screen::SalesReceipt => "Sales receipt",
            Screen::SalesSettings => "Sales settings",
            Screen::FixedAsset => "Fixed asset",
            Screen::FixedAssets => "Fixed assets",
            Screen::PeriodClose => "Period close",
            Screen::AssetPolicy => "Asset policy",
            Screen::GroupOwnership => "Ownership evidence",
            Screen::FinanceAccount => "Chart account",
            Screen::FinanceReportRow => "Report row",
            Screen::BankProfile => "Bank profile",
            Screen::FinanceRecognition => "Finance recognition",
            Screen::FinanceObligation => "Finance obligation",
            Screen::GroupEdition => "Group edition",
            Screen::SupplierBatch => "Supplier batch",
            Screen::AgingBucket => "Aging bucket",
            Screen::Intercompany => "Intercompany transaction",
            Screen::ConsolidationElimination => "Consolidation elimination",
            Screen::GroupAcquisition => "Acquisition evidence",
            Screen::GroupPair => "Paired company documents",
            Screen::AssetPolicyRun => "Asset policy run",
            Screen::Instrument => "Instrument",
            Screen::InstrumentRun => "Instrument run",
            Screen::CalculationRun => "Calculation run",
            Screen::SupplierBatches => "Supplier batches",
            Screen::BookAdjustments => "Book adjustments",
            Screen::Engines => "Calculations",
            Screen::DueDrafts => "Due drafts",
            Screen::Collections => "Collections",
            Screen::Contracts => "Contracts",
            Screen::Instruments => "Instruments",
            Screen::GroupFinance => "Group finance",
            Screen::GroupEditions => "Group editions",
            Screen::ThaiTax => "Thai tax",
            Screen::ExpenseSetup => "Expense setup",
            Screen::NewInvoice => "New invoice",
            Screen::RoleChoice => "Work role",
            Screen::Launch => "Launch",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn aging_bucket_id_ok(text: &str) -> bool {
    id_ok(text) || text.trim() == "90+"
}

fn clean_aging_bucket_id(text: &str) -> Option<String> {
    let text = text.trim();
    aging_bucket_id_ok(text).then(|| text.to_owned())
}

fn detail_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
    erpx_client::ContextIdentity::stamp_with_user(&Some(context.clone()), user)
}

fn detail_key(kind: &str, id: &str, stamp: &str) -> String {
    format!("fin-{kind}-{id}-{stamp}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccessGate {
    Live,
    Checking,
    Revoked,
    Unselected,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccessTag {
    epoch: u64,
    company: String,
    stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccessResult {
    tag: AccessTag,
    result: Result<RoleList, RoleError>,
}

fn sensitive_screen(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::SalesReceipt | Screen::BankStatement | Screen::StatementPackage | Screen::Reports
    )
}

fn access_gate(
    got: &Option<Option<AccessResult>>,
    current: &AccessTag,
    sensitive: bool,
) -> AccessGate {
    if !sensitive {
        return AccessGate::Live;
    }
    let tagged = match got {
        None | Some(None) => return AccessGate::Checking,
        Some(Some(tagged)) => tagged,
    };
    if tagged.tag != *current {
        return AccessGate::Checking;
    }
    let company = tagged.tag.company.as_str();
    match &tagged.result {
        Ok(list) => {
            if selected_still_valid(list, company) {
                AccessGate::Live
            } else if first_use_unselected(list, company) {
                AccessGate::Unselected
            } else {
                AccessGate::Revoked
            }
        }
        Err(RoleError::Unauthenticated(_)) => AccessGate::Revoked,
        Err(_) => AccessGate::Unavailable,
    }
}

fn access_clears(
    got: &Option<Option<AccessResult>>,
    current: &AccessTag,
    sensitive: bool,
) -> bool {
    access_gate(got, current, sensitive) == AccessGate::Revoked
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Invoice(String, String),
    Journal(String),
    Payment(String),
    Refund(String),
    AccrualSchedule(String, String),
    AccrualRun(String, String),
    GroupSource(String, String, Option<String>),
    SalesReceipt(String),
    SalesTab(String),
    CashForecast(String, Option<String>, Option<String>),
    TaxEntry(String, String),
    TaxCorrection(String, String),
    TaxPackage(String, String),
    StatementSource(String, String),
    BusinessBill(String, String),
    BusinessContract(String, String),
    BankMatchGroup(String, String),
    CollectionCase(String, String),
    StatementPackage(String, String),
    ThaiDocument(String, String),
    BankTransaction(String, String),
    BankMatch(String),
    BankStatement(String, String),
    FixedAsset(String),
    PeriodClose(String, String),
    AssetPolicy(String, String),
    GroupOwnership(String, String),
    FinanceAccount(String, String),
    FinanceReportRow(String, String),
    BankProfile(String, String),
    FinanceRecognition(String, String),
    FinanceObligation(String, String),
    GroupEdition(String, String),
    SupplierBatch(String),
    AgingBucket(String, String),
    Intercompany(String, String),
    ConsolidationElimination(String, String),
    GroupAcquisition(String, String),
    GroupPair(String, String),
    AssetPolicyRun(String, String),
    Instrument(String, String),
    InstrumentRun(String),
    CalculationRun(String, String),
    Expense(String, String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
}

fn accrual_section(section: &str) -> Option<String> {
    record_section(Some(section))
        .filter(|_| !section.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Section(Screen),
    Link(Link),
    EmptyRecord,
    Unavailable,
}

fn section_screen(name: &str) -> Option<Screen> {
    let tab = finance_tab(name).or(match name {
        "accounting" => Some(FinanceTab::Journals),
        _ => None,
    })?;
    Some(match tab {
        FinanceTab::Home => Screen::Home,
        FinanceTab::Today => Screen::Today,
        FinanceTab::Invoices => Screen::Invoices,
        FinanceTab::Journals => Screen::Journals,
        FinanceTab::NewJournal => Screen::NewJournal,
        FinanceTab::Bank => Screen::Bank,
        FinanceTab::Payments => Screen::Payments,
        FinanceTab::Refunds => Screen::Refunds,
        FinanceTab::Reports => Screen::Reports,
        FinanceTab::TaxRegister => Screen::TaxPackages,
        FinanceTab::Sales => Screen::Sales,
        FinanceTab::Setup => Screen::Setup,
        FinanceTab::Books => Screen::Books,
        FinanceTab::FixedAssets => Screen::FixedAssets,
        FinanceTab::DueDrafts => Screen::DueDrafts,
        FinanceTab::BookAdjustments => Screen::BookAdjustments,
        FinanceTab::Engines => Screen::Engines,
        FinanceTab::Instruments => Screen::Instruments,
        FinanceTab::Collections => Screen::Collections,
        FinanceTab::Contracts => Screen::Contracts,
        _ => return None,
    })
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let next_slug = role.next.split('/').nth(2).and_then(pct_decode);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let next_slug = role.next.split('/').nth(2).and_then(pct_decode);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Launch(role))
}

fn presented_path(path: &str) -> &str {
    match path
        .strip_prefix("/dom")
        .or_else(|| path.strip_prefix("/blitz"))
    {
        Some(rest) if rest.starts_with('/') => rest,
        _ => path,
    }
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = presented_path(raw.split(['?', '#']).next().unwrap_or_default());
    let hash_at = raw.find('#');
    let query = match raw.find('?') {
        Some(at) if hash_at.map_or(true, |hash| at < hash) => {
            raw[at + 1..].split('#').next().unwrap_or_default()
        }
        _ => "",
    };
    let reports_scan = match raw.find(['?', '#']) {
        Some(at) => &raw[at + 1..],
        None => "",
    };
    if path == "/launch" || path.starts_with("/launch/") {
        if path != "/launch" {
            return Entry::Unavailable;
        }
        return launch_entry_for(slug, Some(query));
    }
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, Some(query));
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "launch" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return launch_entry_for(slug, Some(query));
        }
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, Some(query));
        }
        let entry = entry_for_invoices_new(path, slug, query)
            .or_else(|| entry_for_documents_invoice(path, slug))
            .or_else(|| entry_for_cash_payment_refund(path, slug))
            .or_else(|| entry_for_business_record(path, slug))
            .or_else(|| entry_for_cash_record(path, slug))
            .or_else(|| entry_for_cash_bank(path, slug, query))
            .or_else(|| entry_for_statement_package(path, slug))
            .or_else(|| entry_for_finance_group_acquisition(path, slug))
            .or_else(|| entry_for_budget_sources(path, slug))
            .or_else(|| entry_for_finance_plan(path, slug))
            .or_else(|| entry_for_finance_group_pair(path, slug))
            .or_else(|| entry_for_supplier_batch(path, slug))
            .or_else(|| entry_for_accounting_lists(path, slug))
            .or_else(|| entry_for_document_lists(path, slug))
            .or_else(|| entry_for_collections_list(path, slug))
            .or_else(|| entry_for_group_edition(path, slug))
            .or_else(|| entry_for_sales_new(path, slug, query))
            .or_else(|| entry_for_sales(path, slug, query))
            .or_else(|| entry_for_group_lists(path, slug))
            .or_else(|| entry_for_group_edition_source(path, slug))
            .or_else(|| entry_for_expense_record(path, slug))
            .or_else(|| entry_for_expense_new(path, slug))
            .or_else(|| entry_for_aging_bucket(path, slug))
            .or_else(|| entry_for_trial_balance(path, slug))
            .or_else(|| entry_for_intercompany(path, slug))
            .or_else(|| entry_for_consolidation(path, slug))
            .or_else(|| entry_for_finance_report_snapshot(path, slug))
            .or_else(|| entry_for_finance_group_source(path, slug))
            .or_else(|| entry_for_finance_group_ownership(path, slug))
            .or_else(|| entry_for_accrual_record(path, slug))
            .or_else(|| entry_for_tax_record(path, slug))
            .or_else(|| entry_for_statement_sources(path, slug))
            .or_else(|| entry_for_cash_forecast_sources(path, slug, query))
            .or_else(|| entry_for_thai_document(path, slug))
            .or_else(|| entry_for_setup_policy(path, slug))
            .or_else(|| entry_for_setup_index(path, slug))
            .or_else(|| entry_for_setup_lists(path, slug))
            .or_else(|| entry_for_today_index(path, slug))
            .or_else(|| entry_for_reports_index(path, slug, reports_scan))
            .or_else(|| entry_for_journal_record(path, slug))
            .or_else(|| entry_for_fixed_asset_record(path, slug))
            .or_else(|| entry_for_period_close(path, slug))
            .or_else(|| entry_for_asset_policy_record(path, slug))
            .or_else(|| entry_for_asset_policy_run(path, slug))
            .or_else(|| entry_for_instrument_record(path, slug))
            .or_else(|| entry_for_calculation_run(path, slug))
            .or_else(|| entry_for_record_details(path, slug))
            .or_else(|| entry_for_unpaneled_record(path))
            .or_else(|| entry_for_finance_account_record(path, slug))
            .or_else(|| entry_for_finance_obligation(path, slug))
            .unwrap_or_else(|| entry_for_report_row(path, slug, query));
        if entry == Entry::Nav {
            if let Some(entry) = entry_for_record_catch_all(path, slug) {
                return entry;
            }
        }
        return entry;
    }
    if !path.starts_with("/finance/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "finance" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 {
        if parts[0] != "" || parts[1] != "finance" || parts[2] != slug {
            return Entry::Unavailable;
        }
        if parts[3] == "invoices" {
            match invoices_new_query(query) {
                InvoicesNew::Yes(_) => return Entry::Section(Screen::NewInvoice),
                InvoicesNew::Bad => return Entry::Unavailable,
                InvoicesNew::No => {}
            }
        }
        if parts[3] == "bank" {
            match bank_query(query) {
                BankQuery::Import => return Entry::Section(Screen::BankImport),
                BankQuery::Match(id) => return Entry::Link(Link::BankMatch(id)),
                BankQuery::Bad => return Entry::Unavailable,
                BankQuery::List => {}
            }
        }
        if parts[3] == "sales" && !slug.is_empty() {
            return sales_tab_entry("sales", query);
        }
        if parts[3] == "reports" && !finance_reports_query_ok(reports_scan) {
            return Entry::Unavailable;
        }
        return section_screen(parts[3]).map_or(Entry::Unavailable, Entry::Section);
    }
    if parts.get(3) == Some(&"reports") && parts.get(4) == Some(&"group-editions") {
        if parts.len() == 5
            && parts[0] == ""
            && parts[1] == "finance"
            && parts[2] == slug
            && seg_ok(slug)
        {
            return Entry::Section(Screen::GroupEditions);
        }
        if parts.len() != 8
            || parts[0] != ""
            || parts[1] != "finance"
            || parts[2] != slug
            || !seg_ok(slug)
            || parts[6] != "source"
        {
            return Entry::Unavailable;
        }
        let edition = parts[5];
        let journal = parts[7];
        if edition.trim() != edition
            || !id_ok(edition)
            || journal.trim() != journal
            || !id_ok(journal)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::GroupSource(
            journal.to_owned(),
            "overview".to_owned(),
            Some(edition.to_owned()),
        ));
    }
    if (parts.get(3) == Some(&"documents")
        && parts.get(4) == Some(&"sales")
        && parts.get(5) == Some(&"receipts"))
        || (parts.get(3) == Some(&"sales") && parts.get(4) == Some(&"receipts"))
    {
        return receipt_entry(&raw, slug).unwrap_or(Entry::Unavailable);
    }
    if parts.get(3) == Some(&"documents") && parts.get(4) == Some(&"expenses") {
        if (parts.len() != 6 && parts.len() != 7)
            || parts[0] != ""
            || parts[1] != "finance"
            || parts[2] != slug
            || !seg_ok(slug)
        {
            return Entry::Unavailable;
        }
        let id = parts[5];
        if id == "new" {
            return if parts.len() == 6 {
                Entry::Section(Screen::NewExpense)
            } else {
                Entry::Unavailable
            };
        }
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        let section = if parts.len() == 7 {
            match accrual_section(parts[6]) {
                Some(section) => section,
                None => return Entry::Unavailable,
            }
        } else {
            "overview".to_owned()
        };
        return Entry::Link(Link::Expense(id.to_owned(), section));
    }
    if parts.get(3) == Some(&"documents") && parts.get(4) == Some(&"invoices") {
        if (parts.len() != 5 && parts.len() != 6 && parts.len() != 7)
            || parts[0] != ""
            || parts[1] != "finance"
            || parts[2] != slug
            || !seg_ok(slug)
        {
            return Entry::Unavailable;
        }
        if parts.len() == 5 {
            return match invoices_new_query(query) {
                InvoicesNew::Yes(_) => Entry::Section(Screen::NewInvoice),
                InvoicesNew::Bad => Entry::Unavailable,
                InvoicesNew::No => Entry::Section(Screen::Invoices),
            };
        }
        let id = parts[5];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        let section = if parts.len() == 7 {
            match accrual_section(parts[6]) {
                Some(section) => section,
                None => return Entry::Unavailable,
            }
        } else {
            "overview".to_owned()
        };
        return Entry::Link(Link::Invoice(id.to_owned(), section));
    }
    if parts.get(3) == Some(&"tax") && parts.get(4) == Some(&"packages") {
        if parts.len() != 6
            || parts[0] != ""
            || parts[1] != "finance"
            || parts[2] != slug
            || !seg_ok(slug)
        {
            return Entry::Unavailable;
        }
        let id = parts[5];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::TaxPackage(id.to_owned(), "overview".to_owned()));
    }
    if parts.get(3) == Some(&"accounting")
        && parts.get(4) == Some(&"tax")
        && parts.get(5) == Some(&"packages")
    {
        if (parts.len() != 7 && parts.len() != 8)
            || parts[0] != ""
            || parts[1] != "finance"
            || parts[2] != slug
            || !seg_ok(slug)
        {
            return Entry::Unavailable;
        }
        let id = parts[6];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        let section = if parts.len() == 8 {
            match accrual_section(parts[7]) {
                Some(section) => section,
                None => return Entry::Unavailable,
            }
        } else {
            "overview".to_owned()
        };
        return Entry::Link(Link::TaxPackage(id.to_owned(), section));
    }
    if (parts.len() != 5 && parts.len() != 6)
        || parts[0] != ""
        || parts[1] != "finance"
        || parts[2] != slug
    {
        return Entry::Unavailable;
    }
    if parts[3] == "documents" {
        return match (parts[4], parts.len(), parts.get(5).copied()) {
            ("expenses", 6, Some("new")) if parts[2] == slug && !slug.is_empty() => {
                Entry::Section(Screen::NewExpense)
            }
            ("sales", 6, Some("new")) if !slug.is_empty() => {
                match sales_new_query(query) {
                    Some(_) => Entry::Section(Screen::NewInvoice),
                    None => Entry::Unavailable,
                }
            }
            ("sales", 6, Some("settings")) if !slug.is_empty() => {
                Entry::Section(Screen::SalesSettings)
            }
            ("sales", 6, Some(tail @ ("sales" | "invoices" | "quote"))) if !slug.is_empty() => {
                sales_tab_entry(tail, query)
            }
            ("due-drafts", 5, None) if !slug.is_empty() => Entry::Section(Screen::DueDrafts),
            ("contracts", 5, None) if !slug.is_empty() => Entry::Section(Screen::Contracts),
            _ => Entry::Unavailable,
        };
    }
    if parts[3] == "setup" {
        return match (parts.len(), parts[4]) {
            (5, "policy" | "checklist" | "profile" | "chart" | "tools" | "ai" | "thai-documents") if !slug.is_empty() => {
                Entry::Section(Screen::Setup)
            }
            (5, "books") if !slug.is_empty() => Entry::Section(Screen::Books),
            (5, "thai-tax") if !slug.is_empty() => Entry::Section(Screen::ThaiTax),
            (5, "expenses") if !slug.is_empty() => Entry::Section(Screen::ExpenseSetup),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 5 && parts[3] == "sales" {
        return if parts[4] == "settings" && !slug.is_empty() {
            Entry::Section(Screen::SalesSettings)
        } else {
            Entry::Unavailable
        };
    }
    if parts[3] == "today" {
        return if parts.len() == 5 && parts[4] == "waiting" && seg_ok(slug) {
            Entry::Section(Screen::TodayWaiting)
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 5 && parts[3] == "accounting" && !slug.is_empty() {
        return match parts[4] {
            "book-adjustments" => Entry::Section(Screen::BookAdjustments),
            "engines" => Entry::Section(Screen::Engines),
            "instruments" => Entry::Section(Screen::Instruments),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 5 && parts[3] == "cash" && parts[4] == "collections" && !slug.is_empty() {
        return Entry::Section(Screen::Collections);
    }
    if parts.len() == 5 && parts[3] == "reports" && !slug.is_empty() {
        if !finance_reports_query_ok(reports_scan) {
            return Entry::Unavailable;
        }
        return match parts[4] {
            "company" => Entry::Section(Screen::Reports),
            "group" => Entry::Section(Screen::GroupFinance),
            "group-editions" => Entry::Section(Screen::GroupEditions),
            _ => Entry::Unavailable,
        };
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 6 {
        accrual_section(parts[5])
    } else {
        Some("overview".to_owned())
    };
    match (parts[3], parts.len()) {
        ("invoice", 5) => Entry::Link(Link::Invoice(id.to_owned(), "overview".to_owned())),
        ("journal", 5) => Entry::Link(Link::Journal(id.to_owned())),
        ("payment", 5) => Entry::Link(Link::Payment(id.to_owned())),
        ("refund", 5) => Entry::Link(Link::Refund(id.to_owned())),
        ("accrual_schedule" | "accrual-schedule", _) => match section {
            Some(section) => Entry::Link(Link::AccrualSchedule(id.to_owned(), section)),
            None => Entry::Unavailable,
        },
        ("accrual_run" | "accrual-run", _) => match section {
            Some(section) => Entry::Link(Link::AccrualRun(id.to_owned(), section)),
            None => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_expense_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "documents" && w[1] == "expenses");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return parts.contains(&"finance").then_some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"documents")
        || parts.get(finance_at + 2) != Some(&"expenses")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = finance_at + 3;
    if parts.len() == id_at || parts.get(id_at) == Some(&"new") {
        return None;
    }
    let (id, section) = match holdings_record_tail(&parts, id_at) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::Expense(id, section)))
}

fn entry_for_expense_new(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let workspace = parts[2];
    let finance_at = match parts[3] {
        "finance" => 3,
        "@record" if parts.get(4) == Some(&"finance") => 4,
        "@record" => return None,
        "branches" => {
            if parts[5] == "finance" {
                if parts[4].is_empty() || parts[4].trim() != parts[4] {
                    return Some(Entry::Unavailable);
                }
                5
            } else if parts[5] == "@record" && parts.get(6) == Some(&"finance") {
                if parts[4].is_empty() || parts[4].trim() != parts[4] {
                    return Some(Entry::Unavailable);
                }
                6
            } else if parts[5] == "departments" {
                if parts.get(7) == Some(&"@record") && parts.get(8) == Some(&"finance") {
                    if parts[4].is_empty()
                        || parts[4].trim() != parts[4]
                        || parts[6].is_empty()
                        || parts[6].trim() != parts[6]
                    {
                        return Some(Entry::Unavailable);
                    }
                    8
                } else if parts.len() < 8 || parts[7] != "finance" {
                    return None;
                } else if parts[4].is_empty()
                    || parts[4].trim() != parts[4]
                    || parts[6].is_empty()
                    || parts[6].trim() != parts[6]
                {
                    return Some(Entry::Unavailable);
                } else {
                    7
                }
            } else {
                return None;
            }
        }
        "departments" => {
            if parts.get(5) == Some(&"@record") && parts.get(6) == Some(&"finance") {
                if parts[4].is_empty() || parts[4].trim() != parts[4] {
                    return Some(Entry::Unavailable);
                }
                6
            } else if parts[5] != "finance" {
                return None;
            } else if parts[4].is_empty() || parts[4].trim() != parts[4] {
                return Some(Entry::Unavailable);
            } else {
                5
            }
        }
        _ => return None,
    };
    if parts.get(finance_at + 1) != Some(&"documents") || parts.len() <= finance_at + 2 {
        return None;
    }
    Some(
        if parts.len() == finance_at + 4
            && parts[finance_at + 2] == "expenses"
            && parts[finance_at + 3] == "new"
            && !slug.is_empty()
            && workspace == slug
        {
            Entry::Section(Screen::NewExpense)
        } else {
            Entry::Unavailable
        },
    )
}

const RET_DEFAULT: &str = "view=tracking&tracking=requests";
const RET_KEYS: [&str; 7] = [
    "view",
    "q",
    "queue",
    "type",
    "responsibility",
    "tracking",
    "offset",
];

fn pct_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn ret_value_ok(key: &str, value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    if key == "offset" {
        return value.bytes().all(|byte| byte.is_ascii_digit()) && value.len() <= 9;
    }
    if key == "q" {
        return value.trim() == value
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-' | b'_' | b'.' | b',' | b':')
            });
    }
    value.len() <= 64
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn ret_filters(decoded: &str) -> String {
    if decoded.is_empty()
        || decoded.len() > 1024
        || decoded.chars().any(|ch| ch.is_control())
    {
        return RET_DEFAULT.to_owned();
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for pair in decoded.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if !RET_KEYS.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if !ret_value_ok(key, value) {
            continue;
        }
        let value = value.replace(' ', "+");
        kept.push(format!("{key}={value}"));
    }
    if kept.is_empty() {
        RET_DEFAULT.to_owned()
    } else {
        kept.join("&")
    }
}

fn ret_query(raw: &str) -> String {
    let query = raw.split_once('?').map(|(_, rest)| rest).unwrap_or_default();
    let query = query.split('#').next().unwrap_or_default();
    let mut found = query.split('&').filter_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == "return").then_some(value)
    });
    let Some(first) = found.next() else {
        return RET_DEFAULT.to_owned();
    };
    if found.next().is_some() {
        return RET_DEFAULT.to_owned();
    }
    pct_decode(first).map_or_else(|| RET_DEFAULT.to_owned(), |text| ret_filters(&text))
}

fn seg_ok(seg: &str) -> bool {
    !seg.is_empty()
        && seg.trim() == seg
        && seg != "."
        && seg != ".."
        && id_ok(seg)
}

fn expense_scope(path: &str, slug: &str) -> Option<String> {
    if slug.is_empty() || !seg_ok(slug) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts.first() != Some(&"") || parts[1] != "holdings" || parts[2] != slug {
        return None;
    }
    let finance_at = holdings_finance_at(&parts, true)?;
    let end = if parts.get(finance_at - 1) == Some(&"@record") {
        finance_at - 1
    } else {
        finance_at
    };
    Some(parts[..end].join("/"))
}

fn expense_ret_href(raw: &str, slug: &str) -> Option<String> {
    if entry_for(slug, Some(raw.to_owned())) != Entry::Section(Screen::NewExpense) {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let scope = if path.starts_with("/finance/") {
        format!("/holdings/{slug}")
    } else {
        expense_scope(path, slug)?
    };
    let href = format!("{scope}/work?{}", ret_query(raw));
    (erpx_ui::valid_return_path(&href) && erpx_ui::safe_nav_href(&href)).then_some(href)
}

fn holdings_finance_at(parts: &[&str], record: bool) -> Option<usize> {
    if parts.first() != Some(&"") || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let mut at = 3;
    match parts.get(at).copied() {
        Some("branches") => {
            if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                return None;
            }
            at += 2;
            if parts.get(at) == Some(&"departments") {
                if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                    return None;
                }
                at += 2;
            }
        }
        Some("departments") => {
            if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                return None;
            }
            at += 2;
        }
        _ => {}
    }
    if record && parts.get(at) == Some(&"@record") {
        at += 1;
    }
    (parts.get(at) == Some(&"finance")).then_some(at)
}

fn entry_for_aging_bucket(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        let candidate = parts
            .windows(3)
            .any(|w| w[0] == "accounting" && w[1] == "records" && w[2] == "aging_bucket");
        return candidate.then_some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(finance_at + 3) != Some(&"aging_bucket")
    {
        let misplaced = parts.get(finance_at + 1) == Some(&"@record")
            && parts.get(finance_at + 2) == Some(&"accounting")
            && parts.get(finance_at + 3) == Some(&"records")
            && parts.get(finance_at + 4) == Some(&"aging_bucket");
        return misplaced.then_some(Entry::Unavailable);
    }
    let kind_at = finance_at + 3;
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !aging_bucket_id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::AgingBucket(id.to_owned(), section)))
}

fn entry_for_trial_balance(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "trial_balance"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"trial_balance")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if holdings_record_tail(&parts, kind_at + 1).is_err() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Journals))
}

fn entry_for_intercompany(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        let candidate = parts
            .windows(3)
            .any(|w| w[0] == "accounting" && w[1] == "records" && w[2] == "intercompany");
        return candidate.then_some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(finance_at + 3) != Some(&"intercompany")
    {
        let misplaced = parts.get(finance_at + 1) == Some(&"@record")
            && parts.get(finance_at + 2) == Some(&"accounting")
            && parts.get(finance_at + 3) == Some(&"records")
            && parts.get(finance_at + 4) == Some(&"intercompany");
        return misplaced.then_some(Entry::Unavailable);
    }
    let kind_at = finance_at + 3;
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::Intercompany(id.to_owned(), section)))
}

fn entry_for_consolidation(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        let candidate = parts.windows(3).any(|w| {
            w[0] == "accounting"
                && w[1] == "records"
                && matches!(w[2], "consolidation" | "consolidation_elimination")
        });
        return candidate.then_some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || !matches!(
            parts.get(finance_at + 3).copied(),
            Some("consolidation" | "consolidation_elimination")
        )
    {
        let misplaced = parts.get(finance_at + 1) == Some(&"@record")
            && parts.get(finance_at + 2) == Some(&"accounting")
            && parts.get(finance_at + 3) == Some(&"records")
            && matches!(
                parts.get(finance_at + 4).copied(),
                Some("consolidation" | "consolidation_elimination")
            );
        return misplaced.then_some(Entry::Unavailable);
    }
    let kind_at = finance_at + 3;
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    if parts[kind_at] == "consolidation_elimination" {
        Some(Entry::Link(Link::ConsolidationElimination(
            id.to_owned(),
            section,
        )))
    } else {
        Some(Entry::Section(Screen::Journals))
    }
}

fn entry_for_finance_group_acquisition(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_group_acquisition"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(finance_at + 3) != Some(&"finance_group_acquisition")
    {
        let misplaced = parts.get(finance_at + 1) == Some(&"@record")
            && parts.get(finance_at + 2) == Some(&"accounting")
            && parts.get(finance_at + 3) == Some(&"records")
            && parts.get(finance_at + 4) == Some(&"finance_group_acquisition");
        return misplaced.then_some(Entry::Unavailable);
    }
    let kind_at = finance_at + 3;
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::GroupAcquisition(id.to_owned(), section)))
}

fn entry_for_finance_report_snapshot(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_report_snapshot"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_report_snapshot")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if holdings_record_tail(&parts, kind_at + 1).is_err() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Journals))
}

fn entry_for_setup_policy(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let at = holdings_finance_at(&parts, true)?;
    if parts.get(at + 1) != Some(&"setup") || parts.get(at + 2) != Some(&"policy") {
        return None;
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Setup))
}

const SETUP_SECTIONS: [&str; 13] = [
    "ai",
    "asset-policies",
    "books",
    "chart",
    "checklist",
    "expenses",
    "hospitality-settings",
    "hotel-import",
    "opening",
    "profile",
    "thai-documents",
    "thai-tax",
    "tools",
];

fn entry_for_setup_index(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let mut at = 3;
    match parts.get(at).copied() {
        Some("finance") => {}
        Some("@record") => {}
        Some("branches") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
            if parts.get(at) == Some(&"departments") {
                let seg = parts.get(at + 1).copied()?;
                if !seg_ok(seg) {
                    return (parts.get(at + 2) == Some(&"finance")
                        && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
                }
                at += 2;
            }
        }
        Some("departments") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
        }
        _ => return None,
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance") || parts.get(at + 1) != Some(&"setup") {
        return None;
    }
    if parts[2] != slug || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == at + 2 {
        return Some(Entry::Section(Screen::Setup));
    }
    let section = parts[at + 2];
    if section.is_empty() {
        return Some(Entry::Unavailable);
    }
    if section == "ai"
        || section == "checklist"
        || section == "profile"
        || section == "chart"
        || section == "tools"
        || section == "thai-documents"
    {
        return Some(if parts.len() == at + 3 {
            Entry::Section(Screen::Setup)
        } else {
            Entry::Unavailable
        });
    }
    if section == "books" {
        return Some(if parts.len() == at + 3 {
            Entry::Section(Screen::Books)
        } else {
            Entry::Unavailable
        });
    }
    if section == "policy" || SETUP_SECTIONS.contains(&section) {
        return None;
    }
    Some(Entry::Unavailable)
}

fn entry_for_setup_lists(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let at = holdings_finance_at(&parts, true)?;
    let screen = match (
        parts.get(at + 1).copied(),
        parts.get(at + 2).copied(),
    ) {
        (Some("setup"), Some("thai-tax")) => Screen::ThaiTax,
        (Some("setup"), Some("expenses")) => Screen::ExpenseSetup,
        _ => return None,
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(screen))
}

fn entry_for_today_index(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let mut at = 3;
    match parts.get(at).copied() {
        Some("finance") => {}
        Some("@record") => {}
        Some("branches") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"today"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
            if parts.get(at) == Some(&"departments") {
                let seg = parts.get(at + 1).copied()?;
                if !seg_ok(seg) {
                    return (parts.get(at + 2) == Some(&"finance")
                        && parts.get(at + 3) == Some(&"today"))
                    .then_some(Entry::Unavailable);
                }
                at += 2;
            }
        }
        Some("departments") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"today"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
        }
        _ => return None,
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance") || parts.get(at + 1) != Some(&"today") {
        return None;
    }
    if parts[2] != slug || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == at + 2 {
        return Some(Entry::Section(Screen::Today));
    }
    if parts.len() == at + 3 && parts[at + 2] == "waiting" {
        return Some(Entry::Section(Screen::TodayWaiting));
    }
    Some(Entry::Unavailable)
}

fn entry_for_reports_index(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let mut at = 3;
    match parts.get(at).copied() {
        Some("finance") => {}
        Some("@record") => {}
        Some("branches") => {
            parts.get(at + 1).copied()?;
            at += 2;
            if parts.get(at) == Some(&"departments") {
                parts.get(at + 1).copied()?;
                at += 2;
            }
        }
        Some("departments") => {
            parts.get(at + 1).copied()?;
            at += 2;
        }
        _ => return None,
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance") || parts.get(at + 1) != Some(&"reports") {
        return None;
    }
    if parts[2] != slug || !holding_slug_ok(slug) || !holding_scope_ok(&parts[3..at], false) {
        return Some(Entry::Unavailable);
    }
    if !finance_reports_query_ok(query) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == at + 2 {
        return Some(Entry::Section(Screen::Reports));
    }
    if parts.len() == at + 3 && parts[at + 2] == "company" {
        return Some(Entry::Section(Screen::Reports));
    }
    Some(Entry::Unavailable)
}

fn entry_for_record_catch_all(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.first() != Some(&"") || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let record_at = parts.iter().position(|part| *part == "@record")?;
    let scoped = match record_at {
        3 => true,
        5 => matches!(parts[3], "branches" | "departments") && seg_ok(parts[4]),
        7 => {
            parts[3] == "branches"
                && seg_ok(parts[4])
                && parts[5] == "departments"
                && seg_ok(parts[6])
        }
        _ => return None,
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) || !scoped {
        return Some(Entry::Unavailable);
    }
    Some(Entry::EmptyRecord)
}

fn report_row_key(query: &str) -> Result<Option<String>, ()> {
    let mut key: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if name == "cashFlow" {
            return Err(());
        }
        if name != "key" {
            continue;
        }
        if key.is_some() {
            return Err(());
        }
        let decoded = pct_decode(value).ok_or(())?;
        if decoded.trim() != decoded || !id_ok(&decoded) {
            return Err(());
        }
        key = Some(decoded);
    }
    Ok(key)
}

fn entry_for_report_row(path: &str, slug: &str, query: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(kind_at) = parts
        .iter()
        .position(|part| matches!(*part, "finance_report" | "finance_report_row"))
    else {
        return Entry::Nav;
    };
    if kind_at < 2 || parts[kind_at - 2] != "accounting" || parts[kind_at - 1] != "records" {
        return Entry::Nav;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Entry::Unavailable;
    };
    if finance_at + 3 != kind_at {
        return Entry::Unavailable;
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Entry::Unavailable;
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && accrual_section(parts[id_at + 1]).is_none() {
        return Entry::Unavailable;
    }
    if parts[kind_at] == "finance_report_row" {
        return match holdings_record_tail(&parts, id_at) {
            Ok((id, section)) => match report_row_key(query) {
                Ok(Some(key)) => Entry::Link(Link::FinanceReportRow(key, section)),
                Ok(None) => Entry::Link(Link::FinanceReportRow(id, section)),
                Err(()) => Entry::Unavailable,
            },
            Err(()) => Entry::Unavailable,
        };
    }
    Entry::Section(Screen::Reports)
}

fn entry_for_finance_group_source(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let kind_at = parts.iter().enumerate().position(|(at, part)| {
        matches!(*part, "finance_group_source" | "finance_group_sources")
            && at >= 2
            && parts[at - 2] == "accounting"
            && parts[at - 1] == "records"
    })?;
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
        || !seg_ok(slug)
    {
        return Some(Entry::Unavailable);
    }
    let mut at = 3;
    if parts.get(at) == Some(&"branches") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
        if parts.get(at) == Some(&"departments") {
            if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                return Some(Entry::Unavailable);
            }
            at += 2;
        }
    } else if parts.get(at) == Some(&"departments") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance")
        || parts.get(at + 1) != Some(&"accounting")
        || parts.get(at + 2) != Some(&"records")
        || kind_at != at + 3
    {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::GroupSource(id.to_owned(), section, None)))
}

fn entry_for_finance_group_ownership(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let kind_at = parts.iter().position(|part| *part == "finance_group_ownership")?;
    if kind_at < 2
        || parts[kind_at - 2] != "accounting"
        || parts[kind_at - 1] != "records"
    {
        return None;
    }
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
        || !seg_ok(slug)
    {
        return Some(Entry::Unavailable);
    }
    let mut at = 3;
    if parts.get(at) == Some(&"branches") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
        if parts.get(at) == Some(&"departments") {
            if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                return Some(Entry::Unavailable);
            }
            at += 2;
        }
    } else if parts.get(at) == Some(&"departments") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance")
        || parts.get(at + 1) != Some(&"accounting")
        || parts.get(at + 2) != Some(&"records")
        || kind_at != at + 3
    {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::GroupOwnership(id.to_owned(), section)))
}

fn sales_query_tab(query: &str) -> Option<&'static str> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == "tab").then(|| sales_tab_for_tail(value)).flatten()
    })
}

fn sales_tab_entry(tail: &str, query: &str) -> Entry {
    let tab = sales_tab_for_tail(tail)
        .filter(|tab| *tab != "invoices")
        .or_else(|| sales_query_tab(query).filter(|tab| *tab != "invoices"));
    match tab {
        Some(tab) => Entry::Link(Link::SalesTab(tab.to_owned())),
        None => Entry::Section(Screen::Sales),
    }
}

fn sales_tab_route(current: &str, slug: &str, tab: &str) -> Option<String> {
    let tail = match sales_tab_for_tail(tab)? {
        "quotations" => "quote",
        other => other,
    };
    let path = current.split(['?', '#']).next().unwrap_or_default();
    let raw: Vec<&str> = path.split('/').collect();
    let (base, parts): (&str, Vec<&str>) = match raw.get(1).copied() {
        Some("dom") | Some("blitz") => {
            if matches!(raw.get(2).copied(), Some("dom") | Some("blitz")) {
                return None;
            }
            (
                if raw[1] == "dom" { "/dom" } else { "/blitz" },
                path[1 + raw[1].len()..].split('/').collect(),
            )
        }
        _ => ("", raw),
    };
    let query = current
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, rest)| rest)
        .unwrap_or_default();
    let mut product_count = 0;
    let mut product_finance = false;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, Some(value)),
            None => (pair, None),
        };
        if pct_decode(key).as_deref() == Some("product") {
            product_count += 1;
            product_finance = value.is_some_and(|value| pct_decode(value).as_deref() == Some("finance"));
        }
    }
    let product = (product_count == 1 && product_finance).then_some("&product=finance").unwrap_or_default();
    if parts.first() == Some(&"") && parts.get(1) == Some(&"holdings") {
        let finance_at = holdings_finance_at(&parts, false)?;
        if parts.get(2) != Some(&slug) || !seg_ok(slug) {
            return None;
        }
        let rest = &parts[finance_at + 1..];
        let on_sales = rest == &["sales"][..]
            || (rest.len() == 2 && rest[0] == "sales" && rest[1] != "settings")
            || (rest.len() == 3
                && rest[0] == "documents"
                && rest[1] == "sales"
                && rest[2] != "settings");
        if !on_sales {
            return None;
        }
        return Some(format!("{base}{}/sales/{tail}", parts[..=finance_at].join("/")));
    }
    if parts.first() == Some(&"")
        && parts.get(1) == Some(&"finance")
        && parts.get(2) == Some(&slug)
        && seg_ok(slug)
    {
        if parts.len() == 4 && parts[3] == "sales" {
            return Some(format!("{base}/finance/{slug}/sales?tab={tab}{product}"));
        }
        if parts.len() == 6 && parts[3] == "documents" && parts[4] == "sales" {
            if tab == "orders" {
                return Some(format!("{base}/finance/{slug}/documents/sales/sales?tab={tab}{product}"));
            }
            let tail_product = if product.is_empty() { "" } else { "?product=finance" };
            return Some(format!("{base}/finance/{slug}/documents/sales/{tail}{tail_product}"));
        }
    }
    None
}

pub(crate) fn receipt_route(raw: &str, slug: &str) -> Option<ReceiptRoute> {
    ReceiptRoute::parse(raw, slug, ReceiptRoutePolicy::LEGACY).ok()
}

fn receipt_entry(raw: &str, slug: &str) -> Option<Entry> {
    receipt_route(raw, slug).map(|route| match route.receipt_id() {
        Some(id) => Entry::Link(Link::SalesReceipt(id.to_owned())),
        None => Entry::Link(Link::SalesTab("receipts".to_owned())),
    })
}

fn receipt_tail(tail: &[&str]) -> bool {
    (tail.len() >= 2 && tail[0] == "sales" && tail[1] == "receipts")
        || (tail.len() >= 3
            && tail[0] == "documents"
            && tail[1] == "sales"
            && tail[2] == "receipts")
}

fn receipt_scope(current: &str, slug: &str) -> Option<(Option<String>, Option<String>)> {
    if current.is_empty() {
        return Some((None, None));
    }
    if let Some(route) = receipt_route(current, slug) {
        return Some((
            route.branch().map(str::to_owned),
            route.department().map(str::to_owned),
        ));
    }
    let path = current.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = presented_path(path).split('/').collect();
    if parts.get(1) != Some(&"holdings") {
        return Some((None, None));
    }
    let finance_at = holdings_finance_at(&parts, false)?;
    if parts.get(2) != Some(&slug) {
        return None;
    }
    match &parts[3..finance_at] {
        [] => Some((None, None)),
        ["branches", branch] => Some((Some(branch.to_string()), None)),
        ["departments", department] => Some((None, Some(department.to_string()))),
        ["branches", branch, "departments", department] => {
            Some((Some(branch.to_string()), Some(department.to_string())))
        }
        _ => None,
    }
}

#[allow(dead_code)]
pub(crate) fn is_sales_receipt_entry(path: &str, holding: &str) -> bool {
    receipt_route(path, holding).is_some()
}

fn holdings_prefix(current: &str, slug: &str) -> Option<String> {
    if !seg_ok(slug) {
        return None;
    }
    let path = current.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = presented_path(path).split('/').collect();
    let finance_at = holdings_finance_at(&parts, false)?;
    if parts.get(2) != Some(&slug) {
        return None;
    }
    Some(parts[..=finance_at].join("/"))
}

fn sales_receipt_route(current: &str, slug: &str, id: &str) -> Option<String> {
    if !seg_ok(slug) {
        return None;
    }
    let id = clean_id(id)?;
    route_prefix(current)?;
    if !current.is_empty()
        && !matches!(
            entry_for(slug, Some(current.to_owned())),
            Entry::Section(Screen::Sales)
                | Entry::Link(Link::SalesTab(_))
                | Entry::Link(Link::SalesReceipt(_))
        )
    {
        return None;
    }
    let (branch, department) = receipt_scope(current, slug)?;
    ReceiptRoute::detail(slug, branch.as_deref(), department.as_deref(), id)
        .ok()
        .map(|route| route.href())
}

fn route_prefix(current: &str) -> Option<&'static str> {
    let path = current.split(['?', '#']).next().unwrap_or_default();
    let raw: Vec<&str> = path.split('/').collect();
    match raw.get(1).copied() {
        Some("dom") | Some("blitz") => {
            if matches!(raw.get(2).copied(), Some("dom") | Some("blitz")) {
                return None;
            }
            Some(if raw[1] == "dom" { "/dom" } else { "/blitz" })
        }
        _ => Some(""),
    }
}

fn sales_receipts_route(current: &str, slug: &str) -> Option<String> {
    if !seg_ok(slug) {
        return None;
    }
    route_prefix(current)?;
    if !current.is_empty()
        && !matches!(
            entry_for(slug, Some(current.to_owned())),
            Entry::Section(Screen::Sales)
                | Entry::Link(Link::SalesTab(_))
                | Entry::Link(Link::SalesReceipt(_))
        )
    {
        return None;
    }
    let (branch, department) = receipt_scope(current, slug)?;
    ReceiptRoute::list(slug, branch.as_deref(), department.as_deref())
        .ok()
        .map(|route| route.href())
}

fn statement_package_route(current: &str, slug: &str, id: &str, section: &str) -> Option<String> {
    if !seg_ok(slug) {
        return None;
    }
    let id = clean_id(id)?;
    if record_section(Some(section)).is_none() {
        return None;
    }
    let base = route_prefix(current)?;
    if !current.is_empty()
        && !matches!(
            entry_for(slug, Some(current.to_owned())),
            Entry::Section(Screen::Reports) | Entry::Link(Link::StatementPackage(..))
        )
    {
        return None;
    }
    Some(format!(
        "{base}/holdings/{slug}/finance/reports/statement-packages/{id}/{section}"
    ))
}

fn reports_route(current: &str, slug: &str) -> Option<String> {
    if !seg_ok(slug) {
        return None;
    }
    let base = route_prefix(current)?;
    if !current.is_empty()
        && !matches!(
            entry_for(slug, Some(current.to_owned())),
            Entry::Section(Screen::Reports) | Entry::Link(Link::StatementPackage(..))
        )
    {
        return None;
    }
    let tail = match holdings_prefix(current, slug) {
        Some(prefix) => format!("{prefix}/reports"),
        None => format!("/holdings/{slug}/finance/reports"),
    };
    Some(format!("{base}{tail}"))
}

fn sync_sales_tab_route(current: &str, slug: &str, tab: &str) {
    let Some(route) = sales_tab_route(current, slug, tab) else {
        return;
    };
    let shown = current.split('#').next().unwrap_or_default();
    if route == shown {
        return;
    }
    push_route(&route);
}

#[cfg(target_arch = "wasm32")]
fn push_route(path: &str) {
    if let Some(window) = web_sys::window() {
        if let Ok(history) = window.history() {
            let _ = history.push_state_with_url(&web_sys::wasm_bindgen::JsValue::NULL, "", Some(path));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn push_route(_path: &str) {}

fn entry_for_sales(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.contains(&"finance")
        && (parts
            .windows(2)
            .any(|w| w[0] == "finance" && w[1] == "sales")
            || parts
                .windows(2)
                .any(|w| w[0] == "documents" && w[1] == "sales"));
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, false) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let tail: Vec<&str> = parts[finance_at + 1..].to_vec();
    Some(
        if receipt_tail(&tail) {
            let mut raw = parts[..=finance_at].join("/");
            raw.push_str("/");
            raw.push_str(&tail.join("/"));
            if !query.is_empty() {
                raw.push('?');
                raw.push_str(query);
            }
            receipt_entry(&raw, slug).unwrap_or(Entry::Unavailable)
        } else if tail == ["sales"] {
            sales_tab_entry("sales", query)
        } else if tail == ["documents", "sales", "sales"]
            || tail == ["documents", "sales", "invoices"]
            || tail == ["documents", "sales", "quote"]
        {
            sales_tab_entry(tail[2], query)
        } else if tail.len() == 2
            && tail[0] == "sales"
            && matches!(tail[1], "orders" | "quote" | "invoices")
        {
            sales_tab_entry(tail[1], query)
        } else if tail == ["sales", "settings"] || tail == ["documents", "sales", "settings"] {
            Entry::Section(Screen::SalesSettings)
        } else {
            Entry::Unavailable
        },
    )
}

fn entry_for_group_lists(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "finance" && w[1] == "reports" && matches!(w[2], "group" | "group-editions")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let screen = match (
        parts.get(finance_at + 1).copied(),
        parts.get(finance_at + 2).copied(),
    ) {
        (Some("reports"), Some("group")) => Screen::GroupFinance,
        (Some("reports"), Some("group-editions")) => Screen::GroupEditions,
        _ => return Some(Entry::Unavailable),
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == finance_at + 3 {
        return Some(Entry::Section(screen));
    }
    if screen == Screen::GroupEditions
        && parts.len() == finance_at + 6
        && parts.get(finance_at + 4) == Some(&"source")
    {
        return None;
    }
    Some(Entry::Unavailable)
}

fn entry_for_group_edition_source(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(3)
        .any(|w| w[0] == "finance" && w[1] == "reports" && w[2] == "group-editions");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, false) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.get(finance_at + 1) != Some(&"reports")
        || parts.get(finance_at + 2) != Some(&"group-editions")
    {
        return Some(Entry::Unavailable);
    }
    if parts.len() != finance_at + 6 || parts.get(finance_at + 4) != Some(&"source") {
        return Some(Entry::Unavailable);
    }
    let edition = parts[finance_at + 3];
    let journal = parts[finance_at + 5];
    if edition.trim() != edition
        || !id_ok(edition)
        || journal.trim() != journal
        || !id_ok(journal)
    {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::GroupSource(
        journal.to_owned(),
        "overview".to_owned(),
        Some(edition.to_owned()),
    )))
}

fn holdings_record_tail(parts: &[&str], id_at: usize) -> Result<(String, String), ()> {
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Err(());
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Err(());
    }
    let section = if parts.len() == id_at + 2 {
        accrual_section(parts[id_at + 1]).ok_or(())?
    } else {
        "overview".to_owned()
    };
    Ok((id.to_owned(), section))
}

fn entry_for_accrual_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting"
            && w[1] == "records"
            && (w[2] == "accrual_schedule" || w[2] == "accrual_run")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || !matches!(
            parts.get(kind_at).copied(),
            Some("accrual_schedule" | "accrual_run")
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(
        if parts[kind_at] == "accrual_schedule" {
            Link::AccrualSchedule(id, section)
        } else {
            Link::AccrualRun(id, section)
        },
    ))
}

fn entry_for_tax_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting"
            && w[1] == "tax"
            && (w[2] == "entries" || w[2] == "corrections" || w[2] == "packages")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"tax")
        || !matches!(
            parts.get(kind_at).copied(),
            Some("entries" | "corrections" | "packages")
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts[kind_at] == "packages" && parts.len() == kind_at + 1 {
        return Some(Entry::Section(Screen::TaxPackages));
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(match parts[kind_at] {
        "entries" => Link::TaxEntry(id, section),
        "corrections" => Link::TaxCorrection(id, section),
        _ => Link::TaxPackage(id, section),
    }))
}

fn entry_for_period_close(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .position(|w| w[0] == "accounting" && w[1] == "close")
        .is_some_and(|at| parts.get(at + 2).is_some());
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 2;
    if parts.get(finance_at + 1) != Some(&"accounting") || parts.get(kind_at) != Some(&"close") {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::PeriodClose(id, section)))
}

fn entry_for_asset_policy_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_asset_policy"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_asset_policy")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::AssetPolicy(id, section)))
}

fn entry_for_asset_policy_run(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_asset_policy_run"
    }) || parts
        .windows(2)
        .any(|w| w[0] == "records" && w[1] == "finance_asset_policy_run");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_asset_policy_run")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::AssetPolicyRun(id, section)))
}

fn entry_for_instrument_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting"
            && w[1] == "records"
            && (w[2] == "finance_instrument" || w[2] == "finance_instrument_run")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || !matches!(
            parts.get(kind_at).copied(),
            Some("finance_instrument" | "finance_instrument_run")
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(match parts[kind_at] {
        "finance_instrument" => Link::Instrument(id, section),
        _ => Link::InstrumentRun(id),
    }))
}

fn entry_for_calculation_run(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "calculation_run"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"calculation_run")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::CalculationRun(id, section)))
}

fn entry_for_record_details(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(kind_at) = parts.iter().position(|part| *part == "record-details") else {
        return None;
    };
    let kind = parts.get(kind_at + 1).copied().unwrap_or_default();
    if !matches!(
        kind,
        "finance_instrument"
            | "finance_instrument_run"
            | "finance_business_bill"
            | "finance_business_contract"
            | "finance_recognition"
            | "finance_asset_policy_run"
            | "accrual_run"
            | "accrual_schedule"
            | "collection_case"
            | "calculation_run"
    ) {
        return None;
    }
    let scoped = (kind_at == 3 && parts.first() == Some(&"") && parts.get(1) == Some(&"holdings"))
        || (kind_at == 4
            && parts.first() == Some(&"")
            && parts.get(1) == Some(&"holdings")
            && parts.get(3) == Some(&"@record"));
    if !scoped || parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 2;
    if parts.len() != id_at + 1 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let overview = || "overview".to_owned();
    Some(Entry::Link(match kind {
        "finance_instrument" => Link::Instrument(id.to_owned(), overview()),
        "finance_instrument_run" => Link::InstrumentRun(id.to_owned()),
        "finance_business_bill" => Link::BusinessBill(id.to_owned(), overview()),
        "finance_business_contract" => Link::BusinessContract(id.to_owned(), overview()),
        "finance_recognition" => Link::FinanceRecognition(id.to_owned(), overview()),
        "finance_asset_policy_run" => Link::AssetPolicyRun(id.to_owned(), overview()),
        "accrual_run" => Link::AccrualRun(id.to_owned(), overview()),
        "accrual_schedule" => Link::AccrualSchedule(id.to_owned(), overview()),
        "collection_case" => Link::CollectionCase(id.to_owned(), overview()),
        _ => Link::CalculationRun(id.to_owned(), overview()),
    }))
}

fn entry_for_unpaneled_record(path: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting"
            && w[1] == "records"
            && (w[2] == "finance_book" || w[2] == "price_list")
    });
    candidate.then_some(Entry::Unavailable)
}

fn entry_for_finance_account_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_account"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_account")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::FinanceAccount(id, section)))
}

fn entry_for_finance_obligation(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_obligation"
    }) || parts
        .windows(2)
        .any(|w| w[0] == "records" && w[1] == "finance_obligation");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_obligation")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::FinanceObligation(id, section)))
}

fn entry_for_statement_sources(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(3)
        .any(|w| w[0] == "accounting" && w[1] == "records" && w[2] == "statement_sources");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"statement_sources")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::StatementSource(id, section)))
}

fn iso_date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: u32 = value[..4].parse().unwrap_or_default();
    let month: u32 = value[5..7].parse().unwrap_or_default();
    let day: u32 = value[8..].parse().unwrap_or_default();
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn forecast_args(query: &str) -> Result<(Option<String>, Option<String>), ()> {
    let mut chart_id: Option<String> = None;
    let mut as_of: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some(pair) => pair,
            None => {
                if matches!(pct_decode(pair).as_deref(), Some("chartId" | "asOf")) {
                    return Err(());
                }
                continue;
            }
        };
        let Some(key) = pct_decode(key) else {
            continue;
        };
        let target = match key.as_str() {
            "chartId" => &mut chart_id,
            "asOf" => &mut as_of,
            _ => continue,
        };
        if target.is_some() {
            return Err(());
        }
        *target = Some(pct_decode(value).ok_or(())?);
    }
    match (chart_id, as_of) {
        (None, None) => Ok((None, None)),
        (Some(chart_id), Some(as_of)) => {
            let chart_ok = !chart_id.is_empty()
                && chart_id.chars().count() <= 180
                && !chart_id.chars().any(|ch| ch.is_control());
            if chart_ok && iso_date_ok(&as_of) {
                Ok((Some(chart_id), Some(as_of)))
            } else {
                Err(())
            }
        }
        _ => Err(()),
    }
}

fn entry_for_cash_forecast_sources(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "cash" && w[1] == "records" && w[2] == "cash_forecast_sources"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"cash")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(finance_at + 3) != Some(&"cash_forecast_sources")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = finance_at + 4;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == id_at + 2 && accrual_section(parts[id_at + 1]).is_none() {
        return Some(Entry::Unavailable);
    }
    let (chart_id, as_of) = match forecast_args(query) {
        Ok(args) => args,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::CashForecast(
        id.to_owned(),
        chart_id,
        as_of,
    )))
}

fn entry_for_journal_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let kind_at = parts.iter().position(|part| *part == "journals")?;
    if kind_at + 1 >= parts.len()
        || parts.get(kind_at.wrapping_sub(1)) != Some(&"accounting")
    {
        return None;
    }
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
        || !seg_ok(slug)
    {
        return Some(Entry::Unavailable);
    }
    let mut at = 3;
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance")
        || parts.get(at + 1) != Some(&"accounting")
        || parts.get(at + 2) != Some(&"journals")
        || kind_at != at + 2
    {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == id_at + 2 && accrual_section(parts[id_at + 1]).is_none() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::Journal(id.to_owned())))
}

fn entry_for_fixed_asset_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let kind_at = parts.iter().position(|part| *part == "assets")?;
    if parts.get(kind_at.wrapping_sub(1)) != Some(&"accounting") {
        return None;
    }
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
        || !seg_ok(slug)
    {
        return Some(Entry::Unavailable);
    }
    let mut at = 3;
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance")
        || parts.get(at + 1) != Some(&"accounting")
        || parts.get(at + 2) != Some(&"assets")
        || kind_at != at + 2
    {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() == id_at {
        return Some(Entry::Section(Screen::FixedAssets));
    }
    if parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == id_at + 2 && accrual_section(parts[id_at + 1]).is_none() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(Link::FixedAsset(id.to_owned())))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NewInvoicePreseed {
    kind: String,
    chart_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum InvoicesNew {
    No,
    Yes(NewInvoicePreseed),
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BankQuery {
    List,
    Import,
    Match(String),
    Bad,
}

fn bank_query(query: &str) -> BankQuery {
    let mut new_value: Option<&str> = None;
    let mut match_value: Option<&str> = None;
    let mut bad = false;
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            bad = true;
            continue;
        };
        if value.is_empty() || value.len() > 200 {
            bad = true;
        }
        match key {
            "new" => {
                if new_value.is_some() {
                    bad = true;
                }
                new_value = Some(value);
            }
            "match" => {
                if match_value.is_some() {
                    bad = true;
                }
                match_value = Some(value);
            }
            "chart"
            | "view"
            | "q"
            | "transactionCursor"
            | "statementCursor"
            | "bankCursor"
            | "cashCursor"
            | "groupCursor"
            | "cashQuery"
            | "print"
            | "brand" => {}
            _ => {
                bad = true;
            }
        }
    }
    match (new_value, match_value) {
        (None, None) => BankQuery::List,
        (Some("1"), None) if !bad => BankQuery::Import,
        (None, Some(id)) if !bad && id.trim() == id && id_ok(id) => {
            BankQuery::Match(id.to_owned())
        }
        _ => BankQuery::Bad,
    }
}

fn invoices_new_query(query: &str) -> InvoicesNew {
    let mut new_value: Option<&str> = None;
    let mut kind_value: Option<&str> = None;
    let mut chart_id_value: Option<&str> = None;
    let mut bad = false;
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else {
            bad = true;
            continue;
        };
        if value.is_empty() || value.len() > 200 {
            bad = true;
        }
        match key {
            "new" => {
                if new_value.is_some() {
                    bad = true;
                }
                new_value = Some(value);
            }
            "kind" => {
                if kind_value.is_some() {
                    bad = true;
                }
                kind_value = Some(value);
            }
            "chartId" => {
                if chart_id_value.is_some() {
                    bad = true;
                }
                chart_id_value = Some(value);
            }
            "q" | "status" | "queue" | "asOf" | "cursor" => {}
            _ => {
                bad = true;
            }
        }
    }
    if let Some(chart_id) = chart_id_value {
        if !id_ok(chart_id) {
            bad = true;
        }
    }
    match new_value {
        None => InvoicesNew::No,
        Some("1")
            if !bad
                && kind_value.is_none_or(|kind| matches!(kind, "receivable" | "payable")) =>
        {
            InvoicesNew::Yes(NewInvoicePreseed {
                kind: kind_value.unwrap_or("receivable").to_owned(),
                chart_id: chart_id_value.map(str::to_owned),
            })
        }
        Some(_) => InvoicesNew::Bad,
    }
}

fn sales_new_query(query: &str) -> Option<NewInvoicePreseed> {
    let mut kind_value: Option<&str> = None;
    let mut chart_id_value: Option<&str> = None;
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (key, value) = part.split_once('=')?;
        if value.is_empty() || value.len() > 200 {
            return None;
        }
        match key {
            "kind" => {
                if kind_value.is_some() {
                    return None;
                }
                kind_value = Some(value);
            }
            "chartId" => {
                if chart_id_value.is_some() || !id_ok(value) {
                    return None;
                }
                chart_id_value = Some(value);
            }
            _ => return None,
        }
    }
    let kind = match kind_value {
        None | Some("invoice" | "receivable") => "receivable",
        Some("payable") => "payable",
        Some(_) => return None,
    };
    Some(NewInvoicePreseed {
        kind: kind.to_owned(),
        chart_id: chart_id_value.map(str::to_owned),
    })
}

fn new_invoice_preseed_from_raw(raw: &str) -> Option<NewInvoicePreseed> {
    let hash_at = raw.find('#');
    let query = match raw.find('?') {
        Some(at) if hash_at.map_or(true, |hash| at < hash) => {
            raw[at + 1..].split('#').next().unwrap_or_default()
        }
        _ => "",
    };
    if raw
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .ends_with("/documents/sales/new")
    {
        return sales_new_query(query);
    }
    match invoices_new_query(query) {
        InvoicesNew::Yes(preseed) => Some(preseed),
        InvoicesNew::No | InvoicesNew::Bad => None,
    }
}

fn entry_for_invoices_new(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "documents" && w[1] == "invoices");
    if !candidate {
        return None;
    }
    let finance_at = holdings_finance_at(&parts, true)?;
    if parts.get(finance_at + 1) != Some(&"documents")
        || parts.get(finance_at + 2) != Some(&"invoices")
    {
        return None;
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return None;
    }
    if parts.len() != finance_at + 3 {
        return None;
    }
    match invoices_new_query(query) {
        InvoicesNew::Yes(_) => Some(Entry::Section(Screen::NewInvoice)),
        InvoicesNew::Bad => Some(Entry::Unavailable),
        InvoicesNew::No => None,
    }
}

fn entry_for_sales_new(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(3)
        .any(|w| w[0] == "documents" && w[1] == "sales" && w[2] == "new");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, false) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(2) != Some(&slug)
        || !seg_ok(slug)
        || parts.len() != finance_at + 4
        || parts.get(finance_at + 1) != Some(&"documents")
        || parts.get(finance_at + 2) != Some(&"sales")
        || parts.get(finance_at + 3) != Some(&"new")
    {
        return Some(Entry::Unavailable);
    }
    Some(match sales_new_query(query) {
        Some(_) => Entry::Section(Screen::NewInvoice),
        None => Entry::Unavailable,
    })
}

fn entry_for_documents_invoice(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "documents" && w[1] == "invoices");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"documents")
        || parts.get(finance_at + 2) != Some(&"invoices")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = finance_at + 3;
    if parts.len() == id_at {
        return Some(Entry::Section(Screen::Invoices));
    }
    if parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::Invoice(id.to_owned(), section)))
}

fn entry_for_cash_payment_refund(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "cash" && (w[1] == "payments" || w[1] == "refunds"));
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"cash")
        || !matches!(
            parts.get(finance_at + 2).copied(),
            Some("payments" | "refunds")
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let id_at = finance_at + 3;
    if parts.len() == id_at {
        return Some(Entry::Section(if parts[finance_at + 2] == "payments" {
            Screen::Payments
        } else {
            Screen::Refunds
        }));
    }
    if parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == id_at + 2 && accrual_section(parts[id_at + 1]).is_none() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Link(if parts[finance_at + 2] == "payments" {
        Link::Payment(id.to_owned())
    } else {
        Link::Refund(id.to_owned())
    }))
}

fn entry_for_business_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting"
            && w[1] == "records"
            && (w[2] == "finance_business_bill"
                || w[2] == "finance_business_contract"
                || w[2] == "finance_recognition")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || !matches!(
            parts.get(kind_at).copied(),
            Some("finance_business_bill" | "finance_business_contract" | "finance_recognition")
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(match parts[kind_at] {
        "finance_business_bill" => Link::BusinessBill(id, section),
        "finance_business_contract" => Link::BusinessContract(id, section),
        _ => Link::FinanceRecognition(id, section),
    }))
}

fn entry_for_cash_record(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "cash"
            && w[1] == "records"
            && (w[2] == "bank_match_group"
                || w[2] == "collection_case"
                || w[2] == "bank_statement"
                || w[2] == "bank_transaction"
                || w[2] == "bank_profile")
    }) || parts
        .windows(2)
        .any(|w| w[0] == "records" && w[1] == "bank_profile");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"cash")
        || parts.get(finance_at + 2) != Some(&"records")
        || !matches!(
            parts.get(kind_at).copied(),
            Some(
                "bank_match_group" | "collection_case" | "bank_statement" | "bank_transaction"
                | "bank_profile",
            )
        )
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(match parts[kind_at] {
        "bank_match_group" => Link::BankMatchGroup(id, section),
        "bank_statement" => Link::BankStatement(id, section),
        "bank_transaction" => Link::BankTransaction(id, section),
        "bank_profile" => Link::BankProfile(id, section),
        _ => Link::CollectionCase(id, section),
    }))
}

fn entry_for_cash_bank(path: &str, slug: &str, query: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(2).any(|w| w[0] == "cash" && w[1] == "bank");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"cash") || parts.get(finance_at + 2) != Some(&"bank") {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != finance_at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(match bank_query(query) {
        BankQuery::Import => Entry::Section(Screen::BankImport),
        BankQuery::Match(id) => Entry::Link(Link::BankMatch(id)),
        BankQuery::Bad => Entry::Unavailable,
        BankQuery::List => Entry::Section(Screen::Bank),
    })
}

fn entry_for_statement_package(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "reports" && w[1] == "statement-packages");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 2;
    if parts.get(finance_at + 1) != Some(&"reports")
        || parts.get(finance_at + 2) != Some(&"statement-packages")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::StatementPackage(id, section)))
}

fn entry_for_thai_document(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "setup" && w[1] == "thai-documents");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 2;
    if parts.get(finance_at + 1) != Some(&"setup")
        || parts.get(finance_at + 2) != Some(&"thai-documents")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(kind_at + 1).is_none() {
        return None;
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::ThaiDocument(id, section)))
}

fn entry_for_finance_group_pair(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_group_pair"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_group_pair")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::GroupPair(id, section)))
}

fn entry_for_supplier_batch(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "cash" && w[1] == "supplier-batches")
        || (holdings_finance_at(&parts, true).is_some()
            && parts.windows(2).any(|w| w[1] == "supplier-batches"));
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"cash")
        || parts.get(finance_at + 2) != Some(&"supplier-batches")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == finance_at + 3 {
        return Some(Entry::Section(Screen::SupplierBatches));
    }
    let (id, _section) = match holdings_record_tail(&parts, finance_at + 3) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::SupplierBatch(id)))
}

fn entry_for_accounting_lists(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(2).any(|w| {
        w[0] == "accounting"
            && matches!(w[1], "book-adjustments" | "engines" | "instruments")
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let screen = match (
        parts.get(finance_at + 1).copied(),
        parts.get(finance_at + 2).copied(),
    ) {
        (Some("accounting"), Some("book-adjustments")) => Screen::BookAdjustments,
        (Some("accounting"), Some("engines")) => Screen::Engines,
        (Some("accounting"), Some("instruments")) => Screen::Instruments,
        _ => return Some(Entry::Unavailable),
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != finance_at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(screen))
}

fn entry_for_document_lists(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "documents" && matches!(w[1], "due-drafts" | "contracts"));
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let screen = match (
        parts.get(finance_at + 1).copied(),
        parts.get(finance_at + 2).copied(),
    ) {
        (Some("documents"), Some("due-drafts")) => Screen::DueDrafts,
        (Some("documents"), Some("contracts")) => Screen::Contracts,
        _ => return Some(Entry::Unavailable),
    };
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != finance_at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(screen))
}

fn entry_for_collections_list(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts
        .windows(2)
        .any(|w| w[0] == "cash" && w[1] == "collections");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    if parts.get(finance_at + 1) != Some(&"cash")
        || parts.get(finance_at + 2) != Some(&"collections")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() != finance_at + 3 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Collections))
}

fn entry_for_group_edition(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_group_edition"
    }) || parts
        .windows(2)
        .any(|w| w[0] == "records" && w[1] == "finance_group_edition");
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_group_edition")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let (id, section) = match holdings_record_tail(&parts, kind_at + 1) {
        Ok(record) => record,
        Err(()) => return Some(Entry::Unavailable),
    };
    Some(Entry::Link(Link::GroupEdition(id, section)))
}

fn entry_for_budget_sources(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_budget_sources"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_budget_sources")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if holdings_record_tail(&parts, kind_at + 1).is_err() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Journals))
}

fn entry_for_finance_plan(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let candidate = parts.windows(3).any(|w| {
        w[0] == "accounting" && w[1] == "records" && w[2] == "finance_plan"
    });
    if !candidate {
        return None;
    }
    let Some(finance_at) = holdings_finance_at(&parts, true) else {
        return Some(Entry::Unavailable);
    };
    let kind_at = finance_at + 3;
    if parts.get(finance_at + 1) != Some(&"accounting")
        || parts.get(finance_at + 2) != Some(&"records")
        || parts.get(kind_at) != Some(&"finance_plan")
    {
        return Some(Entry::Unavailable);
    }
    if parts.get(2) != Some(&slug) || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if holdings_record_tail(&parts, kind_at + 1).is_err() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Journals))
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Section(screen) => Some((*screen, None)),
        Entry::Unavailable | Entry::EmptyRecord => None,
        Entry::Link(link) => Some((
            match link {
                Link::Invoice(..) => Screen::Invoice,
                Link::Journal(_) => Screen::Journal,
                Link::Payment(_) => Screen::Payment,
                Link::Refund(_) => Screen::Refund,
                Link::AccrualSchedule(..) => Screen::AccrualSchedule,
                Link::AccrualRun(..) => Screen::AccrualRun,
                Link::GroupSource(..) => Screen::GroupSource,
                Link::SalesReceipt(_) => Screen::SalesReceipt,
                Link::SalesTab(_) => Screen::Sales,
                Link::CashForecast(..) => Screen::CashForecast,
                Link::TaxEntry(..) => Screen::TaxEntry,
                Link::TaxCorrection(..) => Screen::TaxCorrection,
                Link::TaxPackage(..) => Screen::TaxPackage,
                Link::StatementSource(..) => Screen::StatementSource,
                Link::BusinessBill(..) => Screen::BusinessBill,
                Link::BusinessContract(..) => Screen::BusinessContract,
                Link::BankMatchGroup(..) => Screen::BankMatchGroup,
                Link::CollectionCase(..) => Screen::CollectionCase,
                Link::StatementPackage(..) => Screen::StatementPackage,
                Link::ThaiDocument(..) => Screen::ThaiDocument,
                Link::BankTransaction(..) => Screen::BankTransaction,
                Link::BankMatch(..) => Screen::BankMatchReview,
                Link::BankStatement(..) => Screen::BankStatement,
                Link::FixedAsset(..) => Screen::FixedAsset,
                Link::PeriodClose(..) => Screen::PeriodClose,
                Link::AssetPolicy(..) => Screen::AssetPolicy,
                Link::GroupOwnership(..) => Screen::GroupOwnership,
                Link::FinanceAccount(..) => Screen::FinanceAccount,
                Link::FinanceReportRow(..) => Screen::FinanceReportRow,
                Link::BankProfile(..) => Screen::BankProfile,
                Link::FinanceRecognition(..) => Screen::FinanceRecognition,
                Link::FinanceObligation(..) => Screen::FinanceObligation,
                Link::GroupEdition(..) => Screen::GroupEdition,
                Link::SupplierBatch(_) => Screen::SupplierBatch,
                Link::AgingBucket(..) => Screen::AgingBucket,
                Link::Intercompany(..) => Screen::Intercompany,
                Link::ConsolidationElimination(..) => Screen::ConsolidationElimination,
                Link::GroupAcquisition(..) => Screen::GroupAcquisition,
                Link::GroupPair(..) => Screen::GroupPair,
                Link::AssetPolicyRun(..) => Screen::AssetPolicyRun,
                Link::Instrument(..) => Screen::Instrument,
                Link::InstrumentRun(_) => Screen::InstrumentRun,
                Link::CalculationRun(..) => Screen::CalculationRun,
                Link::Expense(..) => Screen::Expense,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::Launch,
            },
            Some(link.clone()),
        )),
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_FINANCE_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_INVOICE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/invoice/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_JOURNAL_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/journal/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_PAYMENT_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/payment/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_ACCRUAL_SCHEDULE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/accrual_schedule/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_ACCRUAL_RUN_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/accrual_run/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_SALES_RECEIPT_ID")
        .and_then(|value| clean_id(&value))
    {
        return sales_receipt_route("", slug, &id);
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_STATEMENT_PACKAGE_ID")
        .and_then(|value| clean_id(&value))
    {
        let section = crate::select::setting("ERPX_FINANCE_STATEMENT_PACKAGE_SECTION")
            .unwrap_or_else(|| "overview".to_owned());
        return statement_package_route("", slug, &id, &section);
    }
    crate::select::setting("ERPX_FINANCE_REFUND_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/finance/{slug}/refund/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    text: Signal<String>,
    picked: Signal<Option<String>>,
) -> Element {
    lookup_with(title, open, text, picked, None, None, false)
}

fn aging_bucket_lookup(text: Signal<String>, picked: Signal<Option<String>>) -> Element {
    lookup_with("Aging bucket", "Open aging bucket", text, picked, None, None, true)
}

fn cash_forecast_lookup(
    text: Signal<String>,
    picked: Signal<Option<String>>,
    chart: Signal<Option<String>>,
    as_of: Signal<Option<String>>,
) -> Element {
    lookup_with(
        "Cash forecast",
        "Open cash forecast",
        text,
        picked,
        Some(chart),
        Some(as_of),
        false,
    )
}

fn lookup_with(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
    clear_chart: Option<Signal<Option<String>>>,
    clear_as_of: Option<Signal<Option<String>>>,
    allow_plus: bool,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "fin-root",
            section { class: "fin-card", aria_label: "{title}",
                h2 { class: "fin-h2", "{title}" }
                input {
                    class: "fin-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            if let Some(query) = if allow_plus {
                                clean_aging_bucket_id(&text.read())
                            } else {
                                clean_id(&text.read())
                            } {
                                picked.set(Some(query));
                                if let Some(mut cleared) = clear_chart {
                                    cleared.set(None);
                                }
                                if let Some(mut cleared) = clear_as_of {
                                    cleared.set(None);
                                }
                            }
                        }
                    },
                }
                button {
                    class: "fin-btn fin-btn-ghost",
                    type: "button",
                    disabled: !(id_ok(&value) || (allow_plus && value.trim() == "90+")),
                    onclick: move |_| {
                        if let Some(query) = if allow_plus {
                            clean_aging_bucket_id(&text.read())
                        } else {
                            clean_id(&text.read())
                        } {
                            picked.set(Some(query));
                            if let Some(mut cleared) = clear_chart {
                                cleared.set(None);
                            }
                            if let Some(mut cleared) = clear_as_of {
                                cleared.set(None);
                            }
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    FinanceHome(port.0, slug)
}

#[component]
fn TodayView(port: Port, slug: String) -> Element {
    TodayScreen(port.0, slug)
}

#[component]
fn TodayWaitingView(port: Port, slug: String) -> Element {
    let src = port.clone();
    let waiting_res = use_resource(move || {
        let p = src.clone();
        async move { p.0.get_today_waiting().await }
    });
    let got = waiting_res.read();
    match &*got {
        Some(Ok(waiting)) => {
            let rows: Vec<_> = waiting.items.iter().map(today_team_row).collect();
            rsx! {
                div { class: "fin-root",
                    section { class: "fin-card", aria_label: "Today waiting",
                        h2 { class: "fin-h2", "Today waiting" }
                        p { class: "fin-muted", "{slug}" }
                        if !waiting.unavailable_sources.is_empty() {
                            p { class: "fin-muted", role: "status", "Some work sources are temporarily unavailable. These counts may be incomplete. Open the owning page to continue or refresh this view." }
                        }
                        if rows.is_empty() {
                            p { class: "fin-muted", "No records are waiting." }
                        }
                        div { class: "fin-rows",
                            for row in rows {
                                div { class: "fin-row", key: "{row.id}",
                                    span {
                                        span { class: "fin-row-title", "{row.title}" }
                                        span { class: "fin-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(Err(error)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Today waiting",
                    h2 { class: "fin-h2", "Today waiting" }
                    p { class: "fin-muted", "{error}" }
                }
            }
        },
        None => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Today waiting",
                    h2 { class: "fin-h2", "Today waiting" }
                    p { class: "fin-muted", "Loading…" }
                }
            }
        },
    }
}

#[component]
fn InvoicesView(port: Port, slug: String) -> Element {
    InvoiceList(port.0, slug)
}

#[component]
fn InvoiceView(port: Port, slug: String, id: String, section: String) -> Element {
    InvoiceRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn JournalsView(port: Port, slug: String) -> Element {
    JournalList(port.0, slug)
}

#[component]
fn NewJournalView(port: Port, slug: String) -> Element {
    JournalCreate(port.0, slug)
}

#[component]
fn NewExpenseView(port: Port, slug: String) -> Element {
    ExpenseNew(port.0, slug)
}

#[component]
fn NewInvoiceView(port: Port, slug: String, kind: String, chart_id: Option<String>) -> Element {
    SalesNew(port.0, slug, kind, chart_id)
}

#[component]
fn ExpenseView(port: Port, slug: String, id: String, section: String) -> Element {
    ExpenseRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn JournalView(port: Port, slug: String, id: String) -> Element {
    JournalRecord(port.0, slug, id)
}

#[component]
fn FixedAssetView(port: Port, slug: String, id: String) -> Element {
    FixedAssetRecord(port.0, slug, id)
}

#[component]
fn FixedAssetsView(port: Port, slug: String) -> Element {
    FixedAssets(port.0, slug)
}

#[component]
fn PeriodCloseView(port: Port, slug: String, id: String, section: String) -> Element {
    PeriodCloseRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn BankView(port: Port, slug: String) -> Element {
    BankReconciliation(port.0, slug)
}

#[component]
fn BankImportView(port: Port, slug: String) -> Element {
    BankImport(port.0, slug)
}

#[component]
fn BankMatchReviewView(port: Port, slug: String, id: String) -> Element {
    BankMatchReview(port.0, slug, id)
}

#[component]
fn PaymentsView(port: Port, slug: String) -> Element {
    PaymentList(port.0, slug)
}

#[component]
fn PaymentView(port: Port, slug: String, id: String) -> Element {
    PaymentRecord(port.0, slug, id)
}

#[component]
fn RefundsView(port: Port, slug: String) -> Element {
    RefundList(port.0, slug)
}

#[component]
fn RefundView(port: Port, slug: String, id: String) -> Element {
    RefundRecord(port.0, slug, id)
}

#[component]
fn AccrualScheduleView(port: Port, slug: String, id: String, section: String) -> Element {
    AccrualScheduleRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn AssetPolicyView(port: Port, slug: String, id: String, section: String) -> Element {
    AssetPolicyRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn AccrualRunView(port: Port, slug: String, id: String, section: String) -> Element {
    AccrualRunRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn GroupSourceView(
    port: Port,
    slug: String,
    id: String,
    section: String,
    edition: Option<String>,
) -> Element {
    GroupSourceRecordSectionWithEdition(port.0, slug, id, edition, Some(section))
}

#[component]
fn SalesReceiptView(port: Port, slug: String, id: String) -> Element {
    SalesReceiptRecord(port.0, slug, id)
}

#[component]
fn TaxPackagesView(port: Port, slug: String) -> Element {
    TaxPackages(port.0, slug)
}

#[component]
fn GroupOwnershipView(port: Port, slug: String, id: String, section: String) -> Element {
    GroupOwnershipRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn FinanceAccountView(port: Port, slug: String, id: String, section: String) -> Element {
    FinanceAccountRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn FinanceObligationView(port: Port, slug: String, id: String, section: String) -> Element {
    FinanceObligationRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn GroupEditionView(port: Port, slug: String, id: String, section: String) -> Element {
    GroupEditionRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn AgingBucketView(port: Port, slug: String, id: String, section: String) -> Element {
    AgingBucketRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn IntercompanyView(port: Port, slug: String, id: String, section: String) -> Element {
    IntercompanyRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn ConsolidationEliminationView(port: Port, slug: String, id: String, section: String) -> Element {
    ConsolidationEliminationRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn GroupAcquisitionView(port: Port, slug: String, id: String, section: String) -> Element {
    GroupAcquisitionRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn GroupPairView(port: Port, slug: String, id: String, section: String) -> Element {
    GroupPairRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn AssetPolicyRunView(port: Port, slug: String, id: String, section: String) -> Element {
    AssetPolicyRunRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn InstrumentView(port: Port, slug: String, id: String, section: String) -> Element {
    InstrumentRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn InstrumentRunView(port: Port, slug: String, id: String) -> Element {
    InstrumentRunRecord(port.0, slug, id)
}

#[component]
fn CalculationRunView(port: Port, slug: String, id: String, section: String) -> Element {
    CalculationRunRecordPaneSection(port.0, slug, id, Some(section))
}

#[component]
fn SupplierBatchView(port: Port, slug: String, id: String) -> Element {
    let src = port.clone();
    let detail_id = id.clone();
    let res = use_resource(move || {
        let p = src.clone();
        let detail_id = detail_id.clone();
        async move { p.0.get_supplier_batch_detail(&detail_id).await }
    });
    let got = res.read();
    match &*got {
        Some(Ok(Some(detail))) => {
            let batch = &detail.batch;
            if !detail.access.read {
                let note = supplier_batch_denied_note(&detail.access)
                    .unwrap_or_else(|| "Supplier payment batch is not available.".to_owned());
                rsx! {
                    div { class: "fin-root",
                        section { class: "fin-card", aria_label: "Supplier payment batch",
                            h2 { class: "fin-h2", "Supplier payment batch" }
                            p { class: "fin-muted", "{slug}" }
                            p { class: "fin-error", role: "alert", "{note}" }
                        }
                    }
                }
            } else {
                rsx! {
                    div { class: "fin-root",
                        section { class: "fin-card", aria_label: "Supplier payment batch",
                            h2 { class: "fin-h2", "Supplier payment batch" }
                            p { class: "fin-muted", "{slug}" }
                            dl { class: "fin-fields",
                                div { class: "fin-field", dt { "Planned date" } dd { "{batch.planned_date}" } }
                                div { class: "fin-field", dt { "Currency" } dd { "{batch.currency}" } }
                                div { class: "fin-field", dt { "State" } dd { "{batch.status}" } }
                                div { class: "fin-field", dt { "Pending" } dd { "{batch.pending_count}" } }
                                div { class: "fin-field", dt { "Failed" } dd { "{batch.failed_count}" } }
                                div { class: "fin-field", dt { "Uncertain" } dd { "{batch.unknown_count}" } }
                            }
                            h3 { class: "fin-h2", "Instructions" }
                            if detail.items.is_empty() {
                                p { class: "fin-muted", "No instructions returned for this batch." }
                            }
                            for item in &detail.items {
                                p { class: "fin-muted", key: "{item.id}", "{item.invoice_number} · {item.amount_minor} {item.currency} · {item.status}" }
                            }
                        }
                    }
                }
            }
        }
        Some(Ok(None)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Supplier payment batch",
                    h2 { class: "fin-h2", "Supplier payment batch" }
                    p { class: "fin-muted", "{slug}" }
                    p { class: "fin-muted", "Supplier payment batch not found." }
                }
            }
        },
        Some(Err(error)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Supplier payment batch",
                    h2 { class: "fin-h2", "Supplier payment batch" }
                    p { class: "fin-muted", "{slug}" }
                    p { class: "fin-error", role: "alert", "{error}" }
                }
            }
        },
        _ => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Supplier payment batch",
                    h2 { class: "fin-h2", "Supplier payment batch" }
                    p { class: "fin-muted", "{slug}" }
                    p { class: "fin-muted", "Loading…" }
                }
            }
        },
    }
}

#[component]
fn SupplierBatchesView(port: Port, slug: String) -> Element {
    SupplierBatches(port.0, slug)
}

#[component]
fn FinanceReportRowView(port: Port, slug: String, id: String, section: String) -> Element {
    FinanceReportRowRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn CashForecastView(
    port: Port,
    slug: String,
    id: String,
    chart_id: Option<String>,
    as_of: Option<String>,
) -> Element {
    let forecast_src = port.clone();
    let forecast_chart = chart_id.clone();
    let forecast_as_of = as_of.clone();
    let forecast_res = use_resource(move || {
        let p = forecast_src.clone();
        let chart = forecast_chart.clone();
        let as_of = forecast_as_of.clone();
        async move {
            match (&chart, &as_of) {
                (Some(chart), Some(as_of)) => {
                    Some(p.0.get_cash_forecast(chart, Some(as_of)).await)
                }
                _ => None,
            }
        }
    });
    let forecast_got = forecast_res.read();
    match (chart_id, as_of) {
        (None, None) => CashForecastRecord(port.0, slug, id),
        (Some(_), Some(_)) => match &*forecast_got {
            Some(Some(Ok(forecast))) => {
                match forecast.months.iter().find(|month| month.month == id) {
                    Some(month) => rsx! {
                        div { class: "fin-root",
                            section { class: "fin-card", aria_label: "Cash forecast",
                                h2 { class: "fin-h2", "{month.month}" }
                                p { class: "fin-muted", "Movement {month.movement} · closing {month.closing} {forecast.currency}" }
                                p { class: "fin-muted", "Chart {forecast.chart_id} · as of {forecast.as_of} · opening {forecast.opening} · {forecast.basis}" }
                                h3 { class: "fin-h2", "Invoices in this month" }
                                if month.invoice_ids.is_empty() {
                                    p { class: "fin-muted", "No invoices fall in this month." }
                                }
                                for invoice_id in month.invoice_ids.clone() {
                                    p { class: "fin-muted", key: "{invoice_id}", "{invoice_id}" }
                                }
                            }
                        }
                    },
                    None => rsx! {
                        div { class: "fin-root",
                            section { class: "fin-card", aria_label: "Cash forecast",
                                h2 { class: "fin-h2", "Cash forecast month not found" }
                                p { class: "fin-muted", "Cash forecast month not found." }
                            }
                        }
                    },
                }
            }
            Some(Some(Err(error))) => rsx! {
                div { class: "fin-root",
                    section { class: "fin-card", aria_label: "Cash forecast",
                        h2 { class: "fin-h2", "Cash forecast" }
                        p { class: "fin-muted", "{error}" }
                    }
                }
            },
            _ => rsx! {
                div { class: "fin-root",
                    section { class: "fin-card", aria_label: "Cash forecast",
                        h2 { class: "fin-h2", "Cash forecast" }
                        p { class: "fin-muted", "Loading…" }
                    }
                }
            },
        },
        _ => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Cash forecast",
                    h2 { class: "fin-h2", "Cash forecast" }
                    p { class: "fin-muted", "This forecast link is unavailable." }
                }
            }
        },
    }
}

#[component]
fn TaxEntryView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Tax entry record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    TaxEntryRecord(port.0, slug, id)
}

#[component]
fn TaxCorrectionView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "VAT correction record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    TaxCorrectionRecord(port.0, slug, id)
}

#[component]
fn TaxPackageView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Tax package record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    TaxPackageRecord(port.0, slug, id)
}

#[component]
fn StatementSourceView(port: Port, slug: String, id: String, section: String) -> Element {
    StatementSourceRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn BusinessBillView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Business bill record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    BusinessBillRecord(port.0, slug, id)
}

#[component]
fn BusinessContractView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Business contract record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    ContractRecord(port.0, slug, id)
}

#[component]
fn BankMatchGroupView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Bank match group record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    BankMatchGroupRecord(port.0, slug, id)
}

#[component]
fn BankTransactionView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Bank transaction record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    BankTransactionRecord(port.0, slug, id)
}

#[component]
fn BankStatementView(port: Port, slug: String, id: String, section: String) -> Element {
    BankStatementRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn BankProfileView(port: Port, slug: String, id: String, section: String) -> Element {
    BankProfileRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn FinanceRecognitionView(port: Port, slug: String, id: String, section: String) -> Element {
    FinanceRecognitionRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn CollectionCaseView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Collection case record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    CollectionCaseRecord(port.0, slug, id)
}

#[component]
fn StatementPackageView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Statement package record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    StatementPackageRecord(port.0, slug, id)
}

#[component]
fn ThaiDocumentView(port: Port, slug: String, id: String, section: String) -> Element {
    if record_section(Some(&section)).is_none() {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Thai document record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    ThaiDocumentRecord(port.0, slug, id)
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    Reports(port.0, slug)
}

#[component]
fn SalesView(
    port: Port,
    slug: String,
    tab: String,
    on_tab: Callback<String>,
    on_receipt: Option<Callback<String>>,
) -> Element {
    SalesWithTab(port.0, slug, tab, on_tab, on_receipt)
}

#[component]
fn SalesSettingsView(port: Port, slug: String) -> Element {
    SalesSettings(port.0, slug)
}

#[component]
fn SetupView(port: Port, slug: String) -> Element {
    Setup(port.0, slug)
}

#[component]
fn BooksView(port: Port, slug: String) -> Element {
    BookMappings(port.0, slug)
}

#[component]
fn BookAdjustmentsView(port: Port, slug: String) -> Element {
    BookAdjustments(port.0, slug)
}

#[component]
fn EnginesView(port: Port, slug: String) -> Element {
    Engines(port.0, slug)
}

#[component]
fn DueDraftsView(port: Port, slug: String) -> Element {
    DueDrafts(port.0, slug)
}

#[component]
fn CollectionsView(port: Port, slug: String) -> Element {
    Collections(port.0, slug)
}

#[component]
fn ContractsView(port: Port, slug: String) -> Element {
    Contracts(port.0, slug)
}

#[component]
fn InstrumentsView(port: Port, slug: String) -> Element {
    Instruments(port.0, slug)
}

#[component]
fn GroupFinanceView(port: Port, slug: String) -> Element {
    GroupFinance(port.0, slug)
}

#[component]
fn GroupEditionsView(port: Port, slug: String) -> Element {
    GroupEditions(port.0, slug)
}

#[component]
fn ThaiTaxView(port: Port, slug: String) -> Element {
    ThaiTax(port.0, slug)
}

#[component]
fn ExpenseSetupView(port: Port, slug: String) -> Element {
    ExpenseSetup(port.0, slug)
}

#[component]
fn AppView(port: Port, slug: String) -> Element {
    FinanceApp(port.0, slug)
}

const SCREEN_TAB_IDS: [&str; 74] = [
    "fx-fin-launcher-tab-0",
    "fx-fin-launcher-tab-1",
    "fx-fin-launcher-tab-2",
    "fx-fin-launcher-tab-3",
    "fx-fin-launcher-tab-4",
    "fx-fin-launcher-tab-5",
    "fx-fin-launcher-tab-6",
    "fx-fin-launcher-tab-7",
    "fx-fin-launcher-tab-8",
    "fx-fin-launcher-tab-9",
    "fx-fin-launcher-tab-10",
    "fx-fin-launcher-tab-11",
    "fx-fin-launcher-tab-12",
    "fx-fin-launcher-tab-13",
    "fx-fin-launcher-tab-14",
    "fx-fin-launcher-tab-15",
    "fx-fin-launcher-tab-19",
    "fx-fin-launcher-tab-16",
    "fx-fin-launcher-tab-17",
    "fx-fin-launcher-tab-18",
    "fx-fin-launcher-tab-20",
    "fx-fin-launcher-tab-21",
    "fx-fin-launcher-tab-22",
    "fx-fin-launcher-tab-23",
    "fx-fin-launcher-tab-24",
    "fx-fin-launcher-tab-25",
    "fx-fin-launcher-tab-26",
    "fx-fin-launcher-tab-27",
    "fx-fin-launcher-tab-28",
    "fx-fin-launcher-tab-29",
    "fx-fin-launcher-tab-30",
    "fx-fin-launcher-tab-31",
    "fx-fin-launcher-tab-32",
    "fx-fin-launcher-tab-33",
    "fx-fin-launcher-tab-34",
    "fx-fin-launcher-tab-35",
    "fx-fin-launcher-tab-36",
    "fx-fin-launcher-tab-37",
    "fx-fin-launcher-tab-38",
    "fx-fin-launcher-tab-39",
    "fx-fin-launcher-tab-40",
    "fx-fin-launcher-tab-41",
    "fx-fin-launcher-tab-42",
    "fx-fin-launcher-tab-43",
    "fx-fin-launcher-tab-44",
    "fx-fin-launcher-tab-45",
    "fx-fin-launcher-tab-46",
    "fx-fin-launcher-tab-47",
    "fx-fin-launcher-tab-48",
    "fx-fin-launcher-tab-49",
    "fx-fin-launcher-tab-50",
    "fx-fin-launcher-tab-51",
    "fx-fin-launcher-tab-52",
    "fx-fin-launcher-tab-53",
    "fx-fin-launcher-tab-54",
    "fx-fin-launcher-tab-55",
    "fx-fin-launcher-tab-56",
    "fx-fin-launcher-tab-57",
    "fx-fin-launcher-tab-58",
    "fx-fin-launcher-tab-59",
    "fx-fin-launcher-tab-60",
    "fx-fin-launcher-tab-61",
    "fx-fin-launcher-tab-62",
    "fx-fin-launcher-tab-63",
    "fx-fin-launcher-tab-64",
    "fx-fin-launcher-tab-65",
    "fx-fin-launcher-tab-66",
    "fx-fin-launcher-tab-67",
    "fx-fin-launcher-tab-68",
    "fx-fin-launcher-tab-69",
    "fx-fin-launcher-tab-70",
    "fx-fin-launcher-tab-71",
    "fx-fin-launcher-tab-72",
    "fx-fin-launcher-tab-73",
];

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

fn rove(current: usize, count: usize, key: &Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
            Some(trap_next(current, count, false))
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
            Some(trap_next(current, count, true))
        }
        Key::Named(NamedKey::Home) => Some(0),
        Key::Named(NamedKey::End) => Some(count - 1),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

#[component]
fn EmptyRecordView() -> Element {
    EmptyRecordPane()
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

fn role_choice_key(port_key: &str, role: &RoleEntry) -> String {
    format!(
        "{}-{port_key}\u{1f}{}\u{1f}{}\u{1f}{}",
        Screen::RoleChoice.key(),
        role.company,
        role.next,
        role.changed
    )
}

fn launch_key(port_key: &str, role: &RoleEntry) -> String {
    format!(
        "{}-{port_key}\u{1f}{}\u{1f}{}\u{1f}{}",
        Screen::Launch.key(),
        role.company,
        role.next,
        role.changed
    )
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "fin-root",
            section { class: "fin-card", aria_label: "Choose a work role",
                h2 { class: "fin-h2", "Choose a work role" }
                p { class: "fin-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "fin-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "fin-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "fin-muted", "Loading\u{2026}" } },
                    Some(Err(error)) => rsx! {
                        p { class: "fin-muted", role: "alert", "{error}" }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "fin-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "fin-form",
                                strong { "{option.label}" }
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "fin-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "fin-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next_epoch = epoch.read().wrapping_add(1);
                                    epoch.set(next_epoch);
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match select_and_store_validated(&*confirm_port, &confirm_company, &picked) {
                                    Ok(selected) => {
                                        let path = landing_path(&confirm_company, &confirm_next, &selected.href);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next_epoch = epoch.read().wrapping_add(1);
                                        epoch.set(next_epoch);
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn LaunchView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let ready = matches!(&got, Some(Ok(list)) if selected_still_valid(list, &company));
    let revoked = matches!(&got, Some(Ok(list)) if roles_revoked(list, &company));
    let company_effect = company.clone();
    let next_effect = next.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            if selected_still_valid(list, &company_effect) {
                go(&next_effect);
            }
        }
    });
    rsx! {
        div { class: "fin-root",
            section { class: "fin-card", aria_label: "Open Finance workspace",
                h2 { class: "fin-h2", "Open workspace" }
                match got {
                    None => rsx! { p { class: "fin-muted", "Loading\u{2026}" } },
                    Some(Err(error)) => rsx! {
                        p { class: "fin-muted", role: "alert", "{error}" }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if ready => rsx! {
                        p { class: "fin-muted", "Opening your workspace\u{2026}" }
                        a { class: "fin-btn", href: "{next}", "Open workspace" }
                    },
                    Some(Ok(_)) => rsx! {
                        RoleChoiceView { port: port.clone(), company: company.clone(), next: next.clone(), changed: changed || revoked }
                    },
                }
            }
        }
    }
}

fn first_use_reports_target(
    slug: &str,
    raw: Option<&str>,
    hint: Option<String>,
) -> Option<(String, Option<String>, bool)> {
    if slug.is_empty() {
        return None;
    }
    let raw = raw?;
    match entry_for(slug, Some(raw.to_owned())) {
        Entry::Section(Screen::Reports) => Some((
            raw.split('#').next().unwrap_or_default().to_owned(),
            hint,
            false,
        )),
        Entry::Link(Link::RoleChoice(role)) | Entry::Link(Link::Launch(role)) => {
            (entry_for(slug, Some(role.next.clone())) == Entry::Section(Screen::Reports))
                .then_some((role.next.clone(), Some(role.company.clone()), true))
        }
        _ => None,
    }
}

#[component]
fn FirstUseRoleChoice(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    next: String,
    hint: Option<String>,
    explicit: bool,
) -> Element {
    let fetch_base = base.clone();
    let fetch_slug = slug.clone();
    let fetch_headers = headers.clone();
    let fetch_hint = hint.clone();
    let companies = use_resource(move || {
        let base = fetch_base.clone();
        let slug = fetch_slug.clone();
        let headers = fetch_headers.clone();
        let hint = fetch_hint.clone();
        async move {
            let transport = erpx_ui::live_transport();
            first_use_company_remote(&transport, &base, &slug, &headers, hint.as_deref(), explicit)
        }
    });
    let got = companies.read().clone();
    match &got {
        None => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Choose a work role",
                    p { class: "fin-muted", "Loading\u{2026}" }
                }
            }
        },
        Some(Err(FirstUseFail::Auth)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance sign in required",
                    h2 { class: "fin-h2", "Sign in required" }
                    p { class: "fin-muted", "Sign in and choose a company workspace to open Finance." }
                }
            }
        },
        Some(Err(FirstUseFail::Other)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance work role unavailable",
                    h2 { class: "fin-h2", "Work role unavailable" }
                    p { class: "fin-muted", role: "alert", "{FAIL}" }
                }
            }
        },
        Some(Ok(None)) => rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance work role unavailable",
                    h2 { class: "fin-h2", "Work role unavailable" }
                    p { class: "fin-muted", role: "alert", "{NO_ROLE}" }
                }
            }
        },
        Some(Ok(Some(company))) => {
            let role_port: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
                base.clone(),
                slug.clone(),
                headers.clone(),
                company.clone(),
                erpx_ui::live_transport(),
            ));
            rsx! {
                div { key: "{Screen::RoleChoice.key()}",
                    RoleChoiceView { port: RoleWrap(role_port), company: company.clone(), next: next.clone(), changed: false }
                }
            }
        }
    }
}

#[component]
pub fn FinanceStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("FINANCE");
    let selector = crate::select::company_selector();
    let fallback = crate::select::context("FINANCE");
    let fallback_company = fallback.clone().map(|held| held.company().to_owned());
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let resolved = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(resolved);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn FinancePort>>)
    });
    let Gate::Open(context) = opened else {
        let raw = raw_route(&stand.slug);
        let hint = selector.or(fallback_company);
        if let Some((next, hint, explicit)) =
            first_use_reports_target(&stand.slug, raw.as_deref(), hint)
        {
            return rsx! {
                FirstUseRoleChoice {
                    base: stand.base.clone(),
                    slug: stand.slug.clone(),
                    headers: stand.headers.clone(),
                    next,
                    hint,
                    explicit,
                }
            };
        }
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance sign in required",
                    h2 { class: "fin-h2", "Sign in required" }
                    p { class: "fin-muted", "Sign in and choose a company workspace to open Finance." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let stamp = detail_stamp(&context, held_user.as_deref());
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpFinancePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        if let Some(bytes) =
            erpx_ui::live_transport().finance_upload_transport(&scope.base, &scope.slug)
        {
            http = http.with_document_transport(bytes);
        }
        let built: Arc<dyn FinancePort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port: Arc<dyn FinancePort> = memo.read().clone().1.expect("memoized finance port");
    let mut role_memo = use_signal({
        let scoped = Some(scope.clone());
        move || (scoped, None::<Arc<dyn RolePort>>)
    });
    let role_current = role_memo.read().clone();
    if role_current.0.as_ref() != Some(&scope) || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            scope.context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        role_memo.set((Some(scope.clone()), Some(built)));
    }
    let role_port: Arc<dyn RolePort> = role_memo
        .read()
        .clone()
        .1
        .expect("memoized role port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug.clone();
    let expense_ret = raw_route(&stand.slug).and_then(|raw| expense_ret_href(&raw, &slug));
    let new_invoice_preseed = raw_route(&stand.slug).and_then(|raw| new_invoice_preseed_from_raw(&raw));
    let linked_screen = match &entry {
        Entry::Section(screen) => *screen,
        Entry::Link(Link::Invoice(..)) => Screen::Invoice,
        Entry::Link(Link::Journal(_)) => Screen::Journal,
        Entry::Link(Link::Payment(_)) => Screen::Payment,
        Entry::Link(Link::Refund(_)) => Screen::Refund,
        Entry::Link(Link::AccrualSchedule(..)) => Screen::AccrualSchedule,
        Entry::Link(Link::AccrualRun(..)) => Screen::AccrualRun,
        Entry::Link(Link::GroupSource(..)) => Screen::GroupSource,
        Entry::Link(Link::SalesReceipt(_)) => Screen::SalesReceipt,
        Entry::Link(Link::SalesTab(_)) => Screen::Sales,
        Entry::Link(Link::CashForecast(..)) => Screen::CashForecast,
        Entry::Link(Link::TaxEntry(..)) => Screen::TaxEntry,
        Entry::Link(Link::TaxCorrection(..)) => Screen::TaxCorrection,
        Entry::Link(Link::TaxPackage(..)) => Screen::TaxPackage,
        Entry::Link(Link::StatementSource(..)) => Screen::StatementSource,
        Entry::Link(Link::BusinessBill(..)) => Screen::BusinessBill,
        Entry::Link(Link::BusinessContract(..)) => Screen::BusinessContract,
        Entry::Link(Link::BankMatchGroup(..)) => Screen::BankMatchGroup,
        Entry::Link(Link::CollectionCase(..)) => Screen::CollectionCase,
        Entry::Link(Link::StatementPackage(..)) => Screen::StatementPackage,
        Entry::Link(Link::ThaiDocument(..)) => Screen::ThaiDocument,
        Entry::Link(Link::BankTransaction(..)) => Screen::BankTransaction,
        Entry::Link(Link::BankMatch(..)) => Screen::BankMatchReview,
        Entry::Link(Link::BankStatement(..)) => Screen::BankStatement,
        Entry::Link(Link::FixedAsset(_)) => Screen::FixedAsset,
        Entry::Link(Link::PeriodClose(..)) => Screen::PeriodClose,
        Entry::Link(Link::AssetPolicy(..)) => Screen::AssetPolicy,
        Entry::Link(Link::GroupOwnership(..)) => Screen::GroupOwnership,
        Entry::Link(Link::FinanceAccount(..)) => Screen::FinanceAccount,
        Entry::Link(Link::FinanceReportRow(..)) => Screen::FinanceReportRow,
        Entry::Link(Link::BankProfile(..)) => Screen::BankProfile,
        Entry::Link(Link::FinanceRecognition(..)) => Screen::FinanceRecognition,
        Entry::Link(Link::FinanceObligation(..)) => Screen::FinanceObligation,
        Entry::Link(Link::GroupEdition(..)) => Screen::GroupEdition,
        Entry::Link(Link::SupplierBatch(_)) => Screen::SupplierBatch,
        Entry::Link(Link::AgingBucket(..)) => Screen::AgingBucket,
        Entry::Link(Link::Intercompany(..)) => Screen::Intercompany,
        Entry::Link(Link::ConsolidationElimination(..)) => Screen::ConsolidationElimination,
        Entry::Link(Link::GroupAcquisition(..)) => Screen::GroupAcquisition,
        Entry::Link(Link::GroupPair(..)) => Screen::GroupPair,
        Entry::Link(Link::AssetPolicyRun(..)) => Screen::AssetPolicyRun,
        Entry::Link(Link::Instrument(..)) => Screen::Instrument,
        Entry::Link(Link::InstrumentRun(_)) => Screen::InstrumentRun,
        Entry::Link(Link::CalculationRun(..)) => Screen::CalculationRun,
        Entry::Link(Link::Expense(..)) => Screen::Expense,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::Launch,
        Entry::Nav | Entry::Unavailable | Entry::EmptyRecord => Screen::Home,
    };
    let linked_invoice = match &entry {
        Entry::Link(Link::Invoice(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_journal = match &entry {
        Entry::Link(Link::Journal(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payment = match &entry {
        Entry::Link(Link::Payment(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_refund = match &entry {
        Entry::Link(Link::Refund(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_accrual_schedule = match &entry {
        Entry::Link(Link::AccrualSchedule(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_accrual_run = match &entry {
        Entry::Link(Link::AccrualRun(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_group_source = match &entry {
        Entry::Link(Link::GroupSource(id, section, edition)) => {
            Some((id.clone(), section.clone(), edition.clone()))
        }
        _ => None,
    };
    let linked_sales_receipt = match &entry {
        Entry::Link(Link::SalesReceipt(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_sales_tab = match &entry {
        Entry::Link(Link::SalesTab(tab)) => Some(tab.clone()),
        _ => None,
    };
    let linked_cash_forecast = match &entry {
        Entry::Link(Link::CashForecast(id, chart_id, as_of)) => {
            Some((id.clone(), chart_id.clone(), as_of.clone()))
        }
        _ => None,
    };
    let linked_tax_entry = match &entry {
        Entry::Link(Link::TaxEntry(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_tax_correction = match &entry {
        Entry::Link(Link::TaxCorrection(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_tax_package = match &entry {
        Entry::Link(Link::TaxPackage(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_statement_source = match &entry {
        Entry::Link(Link::StatementSource(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_business_bill = match &entry {
        Entry::Link(Link::BusinessBill(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_business_contract = match &entry {
        Entry::Link(Link::BusinessContract(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_bank_match_group = match &entry {
        Entry::Link(Link::BankMatchGroup(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_collection_case = match &entry {
        Entry::Link(Link::CollectionCase(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_statement_package = match &entry {
        Entry::Link(Link::StatementPackage(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_thai_document = match &entry {
        Entry::Link(Link::ThaiDocument(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_bank_transaction = match &entry {
        Entry::Link(Link::BankTransaction(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_bank_statement = match &entry {
        Entry::Link(Link::BankStatement(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_bank_profile = match &entry {
        Entry::Link(Link::BankProfile(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_finance_recognition = match &entry {
        Entry::Link(Link::FinanceRecognition(id, section)) => {
            Some((id.clone(), section.clone()))
        }
        _ => None,
    };
    let linked_fixed_asset = match &entry {
        Entry::Link(Link::FixedAsset(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_period_close = match &entry {
        Entry::Link(Link::PeriodClose(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_asset_policy = match &entry {
        Entry::Link(Link::AssetPolicy(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_group_ownership = match &entry {
        Entry::Link(Link::GroupOwnership(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_finance_account = match &entry {
        Entry::Link(Link::FinanceAccount(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_finance_report_row = match &entry {
        Entry::Link(Link::FinanceReportRow(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_finance_obligation = match &entry {
        Entry::Link(Link::FinanceObligation(id, section)) => {
            Some((id.clone(), section.clone()))
        }
        _ => None,
    };
    let linked_group_edition = match &entry {
        Entry::Link(Link::GroupEdition(id, section)) => {
            Some((id.clone(), section.clone()))
        }
        _ => None,
    };
    let linked_supplier_batch = match &entry {
        Entry::Link(Link::SupplierBatch(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_bank_match = match &entry {
        Entry::Link(Link::BankMatch(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_aging_bucket = match &entry {
        Entry::Link(Link::AgingBucket(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_intercompany = match &entry {
        Entry::Link(Link::Intercompany(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_consolidation_elimination = match &entry {
        Entry::Link(Link::ConsolidationElimination(id, section)) => {
            Some((id.clone(), section.clone()))
        }
        _ => None,
    };
    let linked_group_acquisition = match &entry {
        Entry::Link(Link::GroupAcquisition(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_group_pair = match &entry {
        Entry::Link(Link::GroupPair(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_asset_policy_run = match &entry {
        Entry::Link(Link::AssetPolicyRun(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_instrument = match &entry {
        Entry::Link(Link::Instrument(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_instrument_run = match &entry {
        Entry::Link(Link::InstrumentRun(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_calculation_run = match &entry {
        Entry::Link(Link::CalculationRun(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_expense = match &entry {
        Entry::Link(Link::Expense(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let launch_now = match &entry {
        Entry::Link(Link::Launch(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut tab_focus = use_signal(|| 0usize);
    let mut invoice_text =
        use_signal(|| linked_invoice.clone().map(|(id, _)| id).unwrap_or_default());
    let mut invoice_id = use_signal(|| linked_invoice.clone().map(|(id, _)| id));
    let mut invoice_section =
        use_signal(|| linked_invoice.clone().map(|(_, section)| section));
    let mut journal_text = use_signal(|| linked_journal.clone().unwrap_or_default());
    let mut journal_id = use_signal(|| linked_journal.clone());
    let mut payment_text = use_signal(|| linked_payment.clone().unwrap_or_default());
    let mut payment_id = use_signal(|| linked_payment.clone());
    let mut refund_text = use_signal(|| linked_refund.clone().unwrap_or_default());
    let mut refund_id = use_signal(|| linked_refund.clone());
    let mut accrual_schedule_text = use_signal(|| {
        linked_accrual_schedule
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut accrual_schedule_id =
        use_signal(|| linked_accrual_schedule.clone().map(|(id, _)| id));
    let mut accrual_schedule_section =
        use_signal(|| linked_accrual_schedule.clone().map(|(_, section)| section));
    let mut accrual_run_text =
        use_signal(|| linked_accrual_run.clone().map(|(id, _)| id).unwrap_or_default());
    let mut accrual_run_id = use_signal(|| linked_accrual_run.clone().map(|(id, _)| id));
    let mut accrual_run_section =
        use_signal(|| linked_accrual_run.clone().map(|(_, section)| section));
    let mut group_source_text =
        use_signal(|| linked_group_source.clone().map(|(id, _, _)| id).unwrap_or_default());
    let mut group_source_id = use_signal(|| linked_group_source.clone().map(|(id, _, _)| id));
    let mut group_source_section =
        use_signal(|| linked_group_source.clone().map(|(_, section, _)| section));
    let mut group_source_edition =
        use_signal(|| linked_group_source.clone().and_then(|(_, _, edition)| edition));
    let mut sales_receipt_text =
        use_signal(|| linked_sales_receipt.clone().unwrap_or_default());
    let mut sales_receipt_id = use_signal(|| linked_sales_receipt.clone());
    let mut sales_tab = use_signal(|| linked_sales_tab.clone());
    let mut cash_forecast_text = use_signal(|| {
        linked_cash_forecast
            .clone()
            .map(|(id, _, _)| id)
            .unwrap_or_default()
    });
    let mut cash_forecast_id =
        use_signal(|| linked_cash_forecast.clone().map(|(id, _, _)| id));
    let mut cash_forecast_chart =
        use_signal(|| linked_cash_forecast.clone().and_then(|(_, chart_id, _)| chart_id));
    let mut cash_forecast_as_of =
        use_signal(|| linked_cash_forecast.clone().and_then(|(_, _, as_of)| as_of));
    let mut tax_entry_text =
        use_signal(|| linked_tax_entry.clone().map(|(id, _)| id).unwrap_or_default());
    let mut tax_entry_id = use_signal(|| linked_tax_entry.clone().map(|(id, _)| id));
    let mut tax_entry_section =
        use_signal(|| linked_tax_entry.clone().map(|(_, section)| section));
    let mut tax_correction_text = use_signal(|| {
        linked_tax_correction
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut tax_correction_id =
        use_signal(|| linked_tax_correction.clone().map(|(id, _)| id));
    let mut tax_correction_section =
        use_signal(|| linked_tax_correction.clone().map(|(_, section)| section));
    let mut tax_package_text = use_signal(|| {
        linked_tax_package
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut tax_package_id = use_signal(|| linked_tax_package.clone().map(|(id, _)| id));
    let mut tax_package_section =
        use_signal(|| linked_tax_package.clone().map(|(_, section)| section));
    let mut statement_source_text = use_signal(|| {
        linked_statement_source
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut statement_source_id =
        use_signal(|| linked_statement_source.clone().map(|(id, _)| id));
    let mut statement_source_section =
        use_signal(|| linked_statement_source.clone().map(|(_, section)| section));
    let mut business_bill_text = use_signal(|| {
        linked_business_bill
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut business_bill_id = use_signal(|| linked_business_bill.clone().map(|(id, _)| id));
    let mut business_bill_section =
        use_signal(|| linked_business_bill.clone().map(|(_, section)| section));
    let mut business_contract_text = use_signal(|| {
        linked_business_contract
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut business_contract_id =
        use_signal(|| linked_business_contract.clone().map(|(id, _)| id));
    let mut business_contract_section =
        use_signal(|| linked_business_contract.clone().map(|(_, section)| section));
    let mut bank_match_group_text = use_signal(|| {
        linked_bank_match_group
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut bank_match_group_id =
        use_signal(|| linked_bank_match_group.clone().map(|(id, _)| id));
    let mut bank_match_group_section =
        use_signal(|| linked_bank_match_group.clone().map(|(_, section)| section));
    let mut collection_case_text = use_signal(|| {
        linked_collection_case
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut collection_case_id =
        use_signal(|| linked_collection_case.clone().map(|(id, _)| id));
    let mut collection_case_section =
        use_signal(|| linked_collection_case.clone().map(|(_, section)| section));
    let mut statement_package_text = use_signal(|| {
        linked_statement_package
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut statement_package_id =
        use_signal(|| linked_statement_package.clone().map(|(id, _)| id));
    let mut statement_package_section =
        use_signal(|| linked_statement_package.clone().map(|(_, section)| section));
    let mut thai_document_text = use_signal(|| {
        linked_thai_document
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut thai_document_id = use_signal(|| linked_thai_document.clone().map(|(id, _)| id));
    let mut thai_document_section =
        use_signal(|| linked_thai_document.clone().map(|(_, section)| section));
    let mut bank_transaction_text = use_signal(|| {
        linked_bank_transaction
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut bank_transaction_id =
        use_signal(|| linked_bank_transaction.clone().map(|(id, _)| id));
    let mut bank_transaction_section =
        use_signal(|| linked_bank_transaction.clone().map(|(_, section)| section));
    let mut bank_statement_text = use_signal(|| {
        linked_bank_statement
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut bank_statement_id =
        use_signal(|| linked_bank_statement.clone().map(|(id, _)| id));
    let mut bank_statement_section =
        use_signal(|| linked_bank_statement.clone().map(|(_, section)| section));
    let mut bank_profile_text = use_signal(|| {
        linked_bank_profile
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut bank_profile_id =
        use_signal(|| linked_bank_profile.clone().map(|(id, _)| id));
    let mut bank_profile_section =
        use_signal(|| linked_bank_profile.clone().map(|(_, section)| section));
    let mut finance_recognition_text = use_signal(|| {
        linked_finance_recognition
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut finance_recognition_id =
        use_signal(|| linked_finance_recognition.clone().map(|(id, _)| id));
    let mut finance_recognition_section =
        use_signal(|| linked_finance_recognition.clone().map(|(_, section)| section));
    let mut fixed_asset_text = use_signal(|| linked_fixed_asset.clone().unwrap_or_default());
    let mut fixed_asset_id = use_signal(|| linked_fixed_asset.clone());
    let mut period_close_text =
        use_signal(|| linked_period_close.clone().map(|(id, _)| id).unwrap_or_default());
    let mut period_close_id = use_signal(|| linked_period_close.clone().map(|(id, _)| id));
    let mut period_close_section =
        use_signal(|| linked_period_close.clone().map(|(_, section)| section));
    let mut asset_policy_text =
        use_signal(|| linked_asset_policy.clone().map(|(id, _)| id).unwrap_or_default());
    let mut asset_policy_id = use_signal(|| linked_asset_policy.clone().map(|(id, _)| id));
    let mut asset_policy_section =
        use_signal(|| linked_asset_policy.clone().map(|(_, section)| section));
    let mut group_ownership_text =
        use_signal(|| linked_group_ownership.clone().map(|(id, _)| id).unwrap_or_default());
    let mut group_ownership_id = use_signal(|| linked_group_ownership.clone().map(|(id, _)| id));
    let mut group_ownership_section =
        use_signal(|| linked_group_ownership.clone().map(|(_, section)| section));
    let mut finance_account_text =
        use_signal(|| linked_finance_account.clone().map(|(id, _)| id).unwrap_or_default());
    let mut finance_account_id = use_signal(|| linked_finance_account.clone().map(|(id, _)| id));
    let mut finance_account_section =
        use_signal(|| linked_finance_account.clone().map(|(_, section)| section));
    let mut finance_report_row_text =
        use_signal(|| linked_finance_report_row.clone().map(|(id, _)| id).unwrap_or_default());
    let mut finance_report_row_id =
        use_signal(|| linked_finance_report_row.clone().map(|(id, _)| id));
    let mut finance_report_row_section =
        use_signal(|| linked_finance_report_row.clone().map(|(_, section)| section));
    let mut finance_obligation_text =
        use_signal(|| linked_finance_obligation.clone().map(|(id, _)| id).unwrap_or_default());
    let mut finance_obligation_id =
        use_signal(|| linked_finance_obligation.clone().map(|(id, _)| id));
    let mut finance_obligation_section =
        use_signal(|| linked_finance_obligation.clone().map(|(_, section)| section));
    let mut group_edition_text =
        use_signal(|| linked_group_edition.clone().map(|(id, _)| id).unwrap_or_default());
    let mut group_edition_id =
        use_signal(|| linked_group_edition.clone().map(|(id, _)| id));
    let mut group_edition_section =
        use_signal(|| linked_group_edition.clone().map(|(_, section)| section));
    let mut supplier_batch_text =
        use_signal(|| linked_supplier_batch.clone().unwrap_or_default());
    let mut supplier_batch_id = use_signal(|| linked_supplier_batch.clone());
    let mut bank_match_text = use_signal(|| linked_bank_match.clone().unwrap_or_default());
    let mut bank_match_id = use_signal(|| linked_bank_match.clone());
    let mut aging_bucket_text =
        use_signal(|| linked_aging_bucket.clone().map(|(id, _)| id).unwrap_or_default());
    let mut aging_bucket_id =
        use_signal(|| linked_aging_bucket.clone().map(|(id, _)| id));
    let mut aging_bucket_section =
        use_signal(|| linked_aging_bucket.clone().map(|(_, section)| section));
    let mut intercompany_text =
        use_signal(|| linked_intercompany.clone().map(|(id, _)| id).unwrap_or_default());
    let mut intercompany_id =
        use_signal(|| linked_intercompany.clone().map(|(id, _)| id));
    let mut intercompany_section =
        use_signal(|| linked_intercompany.clone().map(|(_, section)| section));
    let mut consolidation_elimination_text = use_signal(|| {
        linked_consolidation_elimination
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut consolidation_elimination_id =
        use_signal(|| linked_consolidation_elimination.clone().map(|(id, _)| id));
    let mut consolidation_elimination_section = use_signal(|| {
        linked_consolidation_elimination
            .clone()
            .map(|(_, section)| section)
    });
    let mut group_acquisition_text =
        use_signal(|| linked_group_acquisition.clone().map(|(id, _)| id).unwrap_or_default());
    let mut group_acquisition_id =
        use_signal(|| linked_group_acquisition.clone().map(|(id, _)| id));
    let mut group_acquisition_section =
        use_signal(|| linked_group_acquisition.clone().map(|(_, section)| section));
    let mut group_pair_text =
        use_signal(|| linked_group_pair.clone().map(|(id, _)| id).unwrap_or_default());
    let mut group_pair_id = use_signal(|| linked_group_pair.clone().map(|(id, _)| id));
    let mut group_pair_section =
        use_signal(|| linked_group_pair.clone().map(|(_, section)| section));
    let mut asset_policy_run_text =
        use_signal(|| linked_asset_policy_run.clone().map(|(id, _)| id).unwrap_or_default());
    let mut asset_policy_run_id =
        use_signal(|| linked_asset_policy_run.clone().map(|(id, _)| id));
    let mut asset_policy_run_section =
        use_signal(|| linked_asset_policy_run.clone().map(|(_, section)| section));
    let mut instrument_text =
        use_signal(|| linked_instrument.clone().map(|(id, _)| id).unwrap_or_default());
    let mut instrument_id = use_signal(|| linked_instrument.clone().map(|(id, _)| id));
    let mut instrument_section =
        use_signal(|| linked_instrument.clone().map(|(_, section)| section));
    let mut instrument_run_text = use_signal(|| linked_instrument_run.clone().unwrap_or_default());
    let mut instrument_run_id = use_signal(|| linked_instrument_run.clone());
    let mut calculation_run_text =
        use_signal(|| linked_calculation_run.clone().map(|(id, _)| id).unwrap_or_default());
    let mut calculation_run_id = use_signal(|| linked_calculation_run.clone().map(|(id, _)| id));
    let mut calculation_run_section =
        use_signal(|| linked_calculation_run.clone().map(|(_, section)| section));
    let mut expense_text = use_signal(|| linked_expense.clone().map(|(id, _)| id).unwrap_or_default());
    let mut expense_id = use_signal(|| linked_expense.clone().map(|(id, _)| id));
    let mut expense_section = use_signal(|| linked_expense.clone().map(|(_, section)| section));
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_stamp = use_signal(|| stamp.clone());
    if seen_stamp.read().clone() != stamp {
        seen_stamp.set(stamp.clone());
        if seen_entry.read().clone() == entry {
            seen_entry.set(entry.clone());
            let held_screen = *screen.read();
            if matches!(
                held_screen,
                Screen::SalesReceipt | Screen::BankStatement | Screen::StatementPackage
            ) {
                screen.set(linked_screen);
            }
        }
        sales_receipt_text.set(linked_sales_receipt.clone().unwrap_or_default());
        sales_receipt_id.set(linked_sales_receipt.clone());
        sales_tab.set(linked_sales_tab.clone());
        bank_statement_text.set(
            linked_bank_statement
                .clone()
                .map(|(id, _)| id)
                .unwrap_or_default(),
        );
        bank_statement_id.set(linked_bank_statement.clone().map(|(id, _)| id));
        bank_statement_section
            .set(linked_bank_statement.clone().map(|(_, section)| section));
        statement_package_text.set(
            linked_statement_package
                .clone()
                .map(|(id, _)| id)
                .unwrap_or_default(),
        );
        statement_package_id.set(linked_statement_package.clone().map(|(id, _)| id));
        statement_package_section
            .set(linked_statement_package.clone().map(|(_, section)| section));
    }
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Invoice(id, section)) => {
                        invoice_text.set(id.clone());
                        invoice_id.set(Some(id));
                        invoice_section.set(Some(section));
                    }
                    Some(Link::Journal(id)) => {
                        journal_text.set(id.clone());
                        journal_id.set(Some(id));
                    }
                    Some(Link::Payment(id)) => {
                        payment_text.set(id.clone());
                        payment_id.set(Some(id));
                    }
                    Some(Link::Refund(id)) => {
                        refund_text.set(id.clone());
                        refund_id.set(Some(id));
                    }
                    Some(Link::AccrualSchedule(id, section)) => {
                        accrual_schedule_text.set(id.clone());
                        accrual_schedule_id.set(Some(id));
                        accrual_schedule_section.set(Some(section));
                    }
                    Some(Link::AccrualRun(id, section)) => {
                        accrual_run_text.set(id.clone());
                        accrual_run_id.set(Some(id));
                        accrual_run_section.set(Some(section));
                    }
                    Some(Link::GroupSource(id, section, edition)) => {
                        group_source_text.set(id.clone());
                        group_source_id.set(Some(id));
                        group_source_section.set(Some(section));
                        group_source_edition.set(edition);
                    }
                    Some(Link::SalesReceipt(id)) => {
                        sales_receipt_text.set(id.clone());
                        sales_receipt_id.set(Some(id));
                    }
                    Some(Link::SalesTab(tab)) => {
                        sales_tab.set(Some(tab));
                    }
                    Some(Link::CashForecast(id, chart_id, as_of)) => {
                        cash_forecast_text.set(id.clone());
                        cash_forecast_id.set(Some(id));
                        cash_forecast_chart.set(chart_id);
                        cash_forecast_as_of.set(as_of);
                    }
                    Some(Link::TaxEntry(id, section)) => {
                        tax_entry_text.set(id.clone());
                        tax_entry_id.set(Some(id));
                        tax_entry_section.set(Some(section));
                    }
                    Some(Link::TaxCorrection(id, section)) => {
                        tax_correction_text.set(id.clone());
                        tax_correction_id.set(Some(id));
                        tax_correction_section.set(Some(section));
                    }
                    Some(Link::TaxPackage(id, section)) => {
                        tax_package_text.set(id.clone());
                        tax_package_id.set(Some(id));
                        tax_package_section.set(Some(section));
                    }
                    Some(Link::StatementSource(id, section)) => {
                        statement_source_text.set(id.clone());
                        statement_source_id.set(Some(id));
                        statement_source_section.set(Some(section));
                    }
                    Some(Link::BusinessBill(id, section)) => {
                        business_bill_text.set(id.clone());
                        business_bill_id.set(Some(id));
                        business_bill_section.set(Some(section));
                    }
                    Some(Link::BusinessContract(id, section)) => {
                        business_contract_text.set(id.clone());
                        business_contract_id.set(Some(id));
                        business_contract_section.set(Some(section));
                    }
                    Some(Link::BankMatchGroup(id, section)) => {
                        bank_match_group_text.set(id.clone());
                        bank_match_group_id.set(Some(id));
                        bank_match_group_section.set(Some(section));
                    }
                    Some(Link::CollectionCase(id, section)) => {
                        collection_case_text.set(id.clone());
                        collection_case_id.set(Some(id));
                        collection_case_section.set(Some(section));
                    }
                    Some(Link::StatementPackage(id, section)) => {
                        statement_package_text.set(id.clone());
                        statement_package_id.set(Some(id));
                        statement_package_section.set(Some(section));
                    }
                    Some(Link::ThaiDocument(id, section)) => {
                        thai_document_text.set(id.clone());
                        thai_document_id.set(Some(id));
                        thai_document_section.set(Some(section));
                    }
                    Some(Link::BankTransaction(id, section)) => {
                        bank_transaction_text.set(id.clone());
                        bank_transaction_id.set(Some(id));
                        bank_transaction_section.set(Some(section));
                    }
                    Some(Link::BankStatement(id, section)) => {
                        bank_statement_text.set(id.clone());
                        bank_statement_id.set(Some(id));
                        bank_statement_section.set(Some(section));
                    }
                    Some(Link::BankProfile(id, section)) => {
                        bank_profile_text.set(id.clone());
                        bank_profile_id.set(Some(id));
                        bank_profile_section.set(Some(section));
                    }
                    Some(Link::FinanceRecognition(id, section)) => {
                        finance_recognition_text.set(id.clone());
                        finance_recognition_id.set(Some(id));
                        finance_recognition_section.set(Some(section));
                    }
                    Some(Link::FixedAsset(id)) => {
                        fixed_asset_text.set(id.clone());
                        fixed_asset_id.set(Some(id));
                    }
                    Some(Link::PeriodClose(id, section)) => {
                        period_close_text.set(id.clone());
                        period_close_id.set(Some(id));
                        period_close_section.set(Some(section));
                    }
                    Some(Link::AssetPolicy(id, section)) => {
                        asset_policy_text.set(id.clone());
                        asset_policy_id.set(Some(id));
                        asset_policy_section.set(Some(section));
                    }
                    Some(Link::GroupOwnership(id, section)) => {
                        group_ownership_text.set(id.clone());
                        group_ownership_id.set(Some(id));
                        group_ownership_section.set(Some(section));
                    }
                    Some(Link::FinanceAccount(id, section)) => {
                        finance_account_text.set(id.clone());
                        finance_account_id.set(Some(id));
                        finance_account_section.set(Some(section));
                    }
                    Some(Link::FinanceReportRow(id, section)) => {
                        finance_report_row_text.set(id.clone());
                        finance_report_row_id.set(Some(id));
                        finance_report_row_section.set(Some(section));
                    }
                    Some(Link::FinanceObligation(id, section)) => {
                        finance_obligation_text.set(id.clone());
                        finance_obligation_id.set(Some(id));
                        finance_obligation_section.set(Some(section));
                    }
                    Some(Link::GroupEdition(id, section)) => {
                        group_edition_text.set(id.clone());
                        group_edition_id.set(Some(id));
                        group_edition_section.set(Some(section));
                    }
                    Some(Link::SupplierBatch(id)) => {
                        supplier_batch_text.set(id.clone());
                        supplier_batch_id.set(Some(id));
                    }
                    Some(Link::BankMatch(id)) => {
                        bank_match_text.set(id.clone());
                        bank_match_id.set(Some(id));
                    }
                    Some(Link::AgingBucket(id, section)) => {
                        aging_bucket_text.set(id.clone());
                        aging_bucket_id.set(Some(id));
                        aging_bucket_section.set(Some(section));
                    }
                    Some(Link::Intercompany(id, section)) => {
                        intercompany_text.set(id.clone());
                        intercompany_id.set(Some(id));
                        intercompany_section.set(Some(section));
                    }
                    Some(Link::ConsolidationElimination(id, section)) => {
                        consolidation_elimination_text.set(id.clone());
                        consolidation_elimination_id.set(Some(id));
                        consolidation_elimination_section.set(Some(section));
                    }
                    Some(Link::GroupAcquisition(id, section)) => {
                        group_acquisition_text.set(id.clone());
                        group_acquisition_id.set(Some(id));
                        group_acquisition_section.set(Some(section));
                    }
                    Some(Link::GroupPair(id, section)) => {
                        group_pair_text.set(id.clone());
                        group_pair_id.set(Some(id));
                        group_pair_section.set(Some(section));
                    }
                    Some(Link::AssetPolicyRun(id, section)) => {
                        asset_policy_run_text.set(id.clone());
                        asset_policy_run_id.set(Some(id));
                        asset_policy_run_section.set(Some(section));
                    }
                    Some(Link::Instrument(id, section)) => {
                        instrument_text.set(id.clone());
                        instrument_id.set(Some(id));
                        instrument_section.set(Some(section));
                    }
                    Some(Link::InstrumentRun(id)) => {
                        instrument_run_text.set(id.clone());
                        instrument_run_id.set(Some(id));
                    }
                    Some(Link::CalculationRun(id, section)) => {
                        calculation_run_text.set(id.clone());
                        calculation_run_id.set(Some(id));
                        calculation_run_section.set(Some(section));
                    }
                    Some(Link::Expense(id, section)) => {
                        expense_text.set(id.clone());
                        expense_id.set(Some(id));
                        expense_section.set(Some(section));
                    }
                    Some(Link::RoleChoice(_)) => {}
                    Some(Link::Launch(_)) => {}
                    None => {
                        if target == Screen::Sales {
                            sales_tab.set(None);
                        }
                    }
                }
            }
        }
    });
    let mut access_epoch = use_signal(|| 0u64);
    let mut seen_access_stamp = use_signal(|| stamp.clone());
    let mut seen_access_route = use_signal(|| route_tick);
    if seen_access_stamp.read().clone() != stamp || *seen_access_route.read() != route_tick {
        seen_access_stamp.set(stamp.clone());
        seen_access_route.set(route_tick);
        let next_access = access_epoch.read().wrapping_add(1);
        access_epoch.set(next_access);
    }
    let access_memo = role_memo;
    let access_screen = screen;
    let access_tick = access_epoch;
    let access_stamp = stamp.clone();
    let access_fetch_company = context.company().to_owned();
    let access_resource = use_resource(move || {
        let p = access_memo.read().1.clone();
        let current = *access_screen.read();
        let tag = AccessTag {
            epoch: *access_tick.read(),
            company: access_fetch_company.clone(),
            stamp: access_stamp.clone(),
        };
        async move {
            if !sensitive_screen(current) {
                return None;
            }
            match p {
                Some(p) => Some(AccessResult {
                    tag,
                    result: p.list(),
                }),
                None => None,
            }
        }
    });
    let access_company = context.company().to_owned();
    let access_tag_now = AccessTag {
        epoch: *access_epoch.read(),
        company: access_company.clone(),
        stamp: stamp.clone(),
    };
    let access_got = access_resource.read().clone();
    let access_now = access_gate(
        &access_got,
        &access_tag_now,
        sensitive_screen(*screen.read()),
    );
    let access_fetch_company = match &access_got {
        Some(Some(tagged)) => Some(tagged.tag.company.clone()),
        _ => None,
    }
    .unwrap_or_else(|| access_company.clone());
    let access_next = raw_route(&slug).unwrap_or_default();
    let access_key = format!(
        "{}-{}-{}-{}",
        Screen::RoleChoice.key(),
        access_tag_now.epoch,
        access_tag_now.company,
        access_tag_now.stamp
    );
    let mut access_retry_epoch = access_epoch;
    let access_retry = Callback::new(move |_: ()| {
        let next_access = access_retry_epoch.read().wrapping_add(1);
        access_retry_epoch.set(next_access);
    });
    let mut clear_sales_receipt_text = sales_receipt_text;
    let mut clear_sales_receipt_id = sales_receipt_id;
    let mut clear_bank_statement_text = bank_statement_text;
    let mut clear_bank_statement_id = bank_statement_id;
    let mut clear_bank_statement_section = bank_statement_section;
    let mut clear_statement_package_text = statement_package_text;
    let mut clear_statement_package_id = statement_package_id;
    let mut clear_statement_package_section = statement_package_section;
    let access_clear_screen = screen;
    let access_clear_resource = access_resource;
    let access_clear_epoch = access_epoch;
    let access_clear_company = access_company.clone();
    let access_clear_stamp = stamp.clone();
    use_effect(move || {
        let got = access_clear_resource.read().clone();
        let current = AccessTag {
            epoch: *access_clear_epoch.read(),
            company: access_clear_company.clone(),
            stamp: access_clear_stamp.clone(),
        };
        if access_clears(
            &got,
            &current,
            sensitive_screen(*access_clear_screen.read()),
        ) {
            clear_sales_receipt_text.set(String::new());
            clear_sales_receipt_id.set(None);
            clear_bank_statement_text.set(String::new());
            clear_bank_statement_id.set(None);
            clear_bank_statement_section.set(None);
            clear_statement_package_text.set(String::new());
            clear_statement_package_id.set(None);
            clear_statement_package_section.set(None);
        }
    });
    let active = *screen.read();
    let open_invoice = invoice_id.read().clone();
    let open_invoice_section = invoice_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_journal = journal_id.read().clone();
    let open_payment = payment_id.read().clone();
    let open_refund = refund_id.read().clone();
    let open_accrual_schedule = accrual_schedule_id.read().clone();
    let open_accrual_schedule_section = accrual_schedule_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_accrual_run = accrual_run_id.read().clone();
    let open_accrual_run_section = accrual_run_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_source = group_source_id.read().clone();
    let open_group_source_section = group_source_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_source_edition = group_source_edition.read().clone();
    let open_sales_receipt = sales_receipt_id.read().clone();
    let open_sales_tab = sales_tab
        .read()
        .clone()
        .unwrap_or_else(|| "invoices".to_owned());
    let sales_slug = slug.clone();
    let sales_tab_cb = Callback::new(move |tab: String| {
        if sales_tab_for_tail(&tab).is_none() {
            return;
        }
        sales_tab.set(Some(tab.clone()));
        if let Some(current) = raw_route(&sales_slug) {
            sync_sales_tab_route(&current, &sales_slug, &tab);
        }
    });
    let sales_receipt_slug = slug.clone();
    let sales_receipt_cb = Callback::new(move |id: String| {
        let Some(id) = clean_id(&id) else {
            return;
        };
        let current = raw_route(&sales_receipt_slug).unwrap_or_default();
        let Some(route) = sales_receipt_route(&current, &sales_receipt_slug, &id) else {
            return;
        };
        sales_tab.set(Some("receipts".to_owned()));
        sales_receipt_text.set(id.clone());
        sales_receipt_id.set(Some(id));
        screen.set(Screen::SalesReceipt);
        push_route(&route);
    });
    let sales_receipt_back_slug = slug.clone();
    let sales_receipt_back_cb = Callback::new(move |_: ()| {
        let Some(current) = raw_route(&sales_receipt_back_slug) else {
            return;
        };
        let Some(route) = sales_receipts_route(&current, &sales_receipt_back_slug) else {
            return;
        };
        sales_tab.set(Some("receipts".to_owned()));
        screen.set(Screen::Sales);
        push_route(&route);
    });
    let statement_package_back_slug = slug.clone();
    let statement_package_back_cb = Callback::new(move |_: ()| {
        let Some(current) = raw_route(&statement_package_back_slug) else {
            return;
        };
        let Some(route) = reports_route(&current, &statement_package_back_slug) else {
            return;
        };
        screen.set(Screen::Reports);
        push_route(&route);
    });
    let open_cash_forecast = cash_forecast_id.read().clone();
    let open_cash_forecast_chart = cash_forecast_chart.read().clone();
    let open_cash_forecast_as_of = cash_forecast_as_of.read().clone();
    let open_tax_entry = tax_entry_id.read().clone();
    let open_tax_entry_section = tax_entry_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_tax_correction = tax_correction_id.read().clone();
    let open_tax_correction_section = tax_correction_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_tax_package = tax_package_id.read().clone();
    let open_tax_package_section = tax_package_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_statement_source = statement_source_id.read().clone();
    let open_statement_source_section = statement_source_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_business_bill = business_bill_id.read().clone();
    let open_business_bill_section = business_bill_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_business_contract = business_contract_id.read().clone();
    let open_business_contract_section = business_contract_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_bank_match_group = bank_match_group_id.read().clone();
    let open_bank_match_group_section = bank_match_group_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_collection_case = collection_case_id.read().clone();
    let open_collection_case_section = collection_case_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_statement_package = statement_package_id.read().clone();
    let open_statement_package_section = statement_package_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_thai_document = thai_document_id.read().clone();
    let open_thai_document_section = thai_document_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_bank_transaction = bank_transaction_id.read().clone();
    let open_bank_transaction_section = bank_transaction_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_bank_statement = bank_statement_id.read().clone();
    let open_bank_statement_section = bank_statement_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_bank_profile = bank_profile_id.read().clone();
    let open_bank_profile_section = bank_profile_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_finance_recognition = finance_recognition_id.read().clone();
    let open_finance_recognition_section = finance_recognition_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_fixed_asset = fixed_asset_id.read().clone();
    let open_period_close = period_close_id.read().clone();
    let open_period_close_section = period_close_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_asset_policy = asset_policy_id.read().clone();
    let open_asset_policy_section = asset_policy_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_ownership = group_ownership_id.read().clone();
    let open_group_ownership_section = group_ownership_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_finance_account = finance_account_id.read().clone();
    let open_finance_account_section = finance_account_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_finance_report_row = finance_report_row_id.read().clone();
    let open_finance_report_row_section = finance_report_row_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_finance_obligation = finance_obligation_id.read().clone();
    let open_finance_obligation_section = finance_obligation_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_edition = group_edition_id.read().clone();
    let open_group_edition_section = group_edition_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_supplier_batch = supplier_batch_id.read().clone();
    let open_bank_match = bank_match_id.read().clone();
    let open_aging_bucket = aging_bucket_id.read().clone();
    let open_aging_bucket_section = aging_bucket_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_intercompany = intercompany_id.read().clone();
    let open_intercompany_section = intercompany_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_consolidation_elimination = consolidation_elimination_id.read().clone();
    let open_consolidation_elimination_section = consolidation_elimination_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_acquisition = group_acquisition_id.read().clone();
    let open_group_acquisition_section = group_acquisition_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_pair = group_pair_id.read().clone();
    let open_group_pair_section = group_pair_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_asset_policy_run = asset_policy_run_id.read().clone();
    let open_asset_policy_run_section = asset_policy_run_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_instrument = instrument_id.read().clone();
    let open_instrument_section = instrument_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_instrument_run = instrument_run_id.read().clone();
    let open_calculation_run = calculation_run_id.read().clone();
    let open_calculation_run_section = calculation_run_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_expense = expense_id.read().clone();
    let open_expense_section = expense_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let invoice_key = detail_key(
        "invoice",
        open_invoice.as_deref().unwrap_or_default(),
        &stamp,
    );
    let journal_key = detail_key(
        "journal",
        open_journal.as_deref().unwrap_or_default(),
        &stamp,
    );
    let payment_key = detail_key(
        "payment",
        open_payment.as_deref().unwrap_or_default(),
        &stamp,
    );
    let refund_key = detail_key(
        "refund",
        open_refund.as_deref().unwrap_or_default(),
        &stamp,
    );
    let accrual_schedule_key = detail_key(
        "accrual_schedule",
        open_accrual_schedule.as_deref().unwrap_or_default(),
        &stamp,
    );
    let accrual_run_key = detail_key(
        "accrual_run",
        open_accrual_run.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_source_key = format!(
        "{}-{}",
        detail_key(
            "group_source",
            open_group_source.as_deref().unwrap_or_default(),
            &stamp,
        ),
        open_group_source_edition.as_deref().unwrap_or_default()
    );
    let sales_receipt_key = detail_key(
        "sales_receipt",
        open_sales_receipt.as_deref().unwrap_or_default(),
        &stamp,
    );
    let cash_forecast_key = format!(
        "{}-{}-{}",
        detail_key(
            "cash_forecast",
            open_cash_forecast.as_deref().unwrap_or_default(),
            &stamp,
        ),
        open_cash_forecast_chart.as_deref().unwrap_or_default(),
        open_cash_forecast_as_of.as_deref().unwrap_or_default()
    );
    let tax_entry_key = detail_key(
        "tax_entry",
        open_tax_entry.as_deref().unwrap_or_default(),
        &stamp,
    );
    let tax_correction_key = detail_key(
        "tax_correction",
        open_tax_correction.as_deref().unwrap_or_default(),
        &stamp,
    );
    let tax_package_key = detail_key(
        "tax_package",
        open_tax_package.as_deref().unwrap_or_default(),
        &stamp,
    );
    let statement_source_key = detail_key(
        "statement_source",
        open_statement_source.as_deref().unwrap_or_default(),
        &stamp,
    );
    let business_bill_key = detail_key(
        "business_bill",
        open_business_bill.as_deref().unwrap_or_default(),
        &stamp,
    );
    let business_contract_key = detail_key(
        "business_contract",
        open_business_contract.as_deref().unwrap_or_default(),
        &stamp,
    );
    let bank_match_group_key = detail_key(
        "bank_match_group",
        open_bank_match_group.as_deref().unwrap_or_default(),
        &stamp,
    );
    let collection_case_key = detail_key(
        "collection_case",
        open_collection_case.as_deref().unwrap_or_default(),
        &stamp,
    );
    let statement_package_key = detail_key(
        "statement_package",
        open_statement_package.as_deref().unwrap_or_default(),
        &stamp,
    );
    let thai_document_key = detail_key(
        "thai_document",
        open_thai_document.as_deref().unwrap_or_default(),
        &stamp,
    );
    let bank_transaction_key = detail_key(
        "bank_transaction",
        open_bank_transaction.as_deref().unwrap_or_default(),
        &stamp,
    );
    let bank_statement_key = detail_key(
        "bank_statement",
        open_bank_statement.as_deref().unwrap_or_default(),
        &stamp,
    );
    let bank_profile_key = detail_key(
        "bank_profile",
        open_bank_profile.as_deref().unwrap_or_default(),
        &stamp,
    );
    let finance_recognition_key = detail_key(
        "finance_recognition",
        open_finance_recognition.as_deref().unwrap_or_default(),
        &stamp,
    );
    let fixed_asset_key = detail_key(
        "fixed_asset",
        open_fixed_asset.as_deref().unwrap_or_default(),
        &stamp,
    );
    let period_close_key = detail_key(
        "period_close",
        open_period_close.as_deref().unwrap_or_default(),
        &stamp,
    );
    let asset_policy_key = detail_key(
        "asset_policy",
        open_asset_policy.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_ownership_key = detail_key(
        "group_ownership",
        open_group_ownership.as_deref().unwrap_or_default(),
        &stamp,
    );
    let finance_account_key = detail_key(
        "finance_account",
        open_finance_account.as_deref().unwrap_or_default(),
        &stamp,
    );
    let finance_report_row_key = detail_key(
        "finance_report_row",
        open_finance_report_row.as_deref().unwrap_or_default(),
        &stamp,
    );
    let finance_obligation_key = detail_key(
        "finance_obligation",
        open_finance_obligation.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_edition_key = detail_key(
        "finance_group_edition",
        open_group_edition.as_deref().unwrap_or_default(),
        &stamp,
    );
    let supplier_batch_key = detail_key(
        "supplier_batch",
        open_supplier_batch.as_deref().unwrap_or_default(),
        &stamp,
    );
    let bank_match_key = detail_key(
        "bank_match",
        open_bank_match.as_deref().unwrap_or_default(),
        &stamp,
    );
    let aging_bucket_key = detail_key(
        "aging_bucket",
        open_aging_bucket.as_deref().unwrap_or_default(),
        &stamp,
    );
    let intercompany_key = detail_key(
        "intercompany",
        open_intercompany.as_deref().unwrap_or_default(),
        &stamp,
    );
    let consolidation_elimination_key = detail_key(
        "consolidation_elimination",
        open_consolidation_elimination.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_acquisition_key = detail_key(
        "finance_group_acquisition",
        open_group_acquisition.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_pair_key = detail_key(
        "finance_group_pair",
        open_group_pair.as_deref().unwrap_or_default(),
        &stamp,
    );
    let asset_policy_run_key = detail_key(
        "finance_asset_policy_run",
        open_asset_policy_run.as_deref().unwrap_or_default(),
        &stamp,
    );
    let instrument_key = detail_key(
        "finance_instrument",
        open_instrument.as_deref().unwrap_or_default(),
        &stamp,
    );
    let instrument_run_key = detail_key(
        "finance_instrument_run",
        open_instrument_run.as_deref().unwrap_or_default(),
        &stamp,
    );
    let calculation_run_key = detail_key(
        "calculation_run",
        open_calculation_run.as_deref().unwrap_or_default(),
        &stamp,
    );
    let expense_key = detail_key(
        "expense",
        open_expense.as_deref().unwrap_or_default(),
        &stamp,
    );
    let view = Port(port);
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = if entry == Entry::EmptyRecord && active == Screen::Home {
        rsx! {
            EmptyRecordView {}
        }
    } else {
        match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}-{stamp}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TodayWaiting => rsx! {
            div { key: "{Screen::TodayWaiting.key()}-{stamp}",
                TodayWaitingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Today => rsx! {
            div { key: "{Screen::Today.key()}-{stamp}",
                TodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoices => rsx! {
            div { key: "{Screen::Invoices.key()}-{stamp}",
                InvoicesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoice => rsx! {
            { lookup("Invoice", "Open invoice", invoice_text, invoice_id) }
            if let Some(id) = &open_invoice {
                div { key: "{invoice_key}",
                    InvoiceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_invoice_section.clone() }
                }
            }
        },
        Screen::Journals => rsx! {
            div { key: "{Screen::Journals.key()}-{stamp}",
                JournalsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewJournal => rsx! {
            div { key: "{Screen::NewJournal.key()}-{stamp}",
                NewJournalView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewExpense => rsx! {
            div { key: "{Screen::NewExpense.key()}-{stamp}",
                if let Some(href) = &expense_ret {
                    a { class: "fin-btn fin-btn-ghost", href: "{href}", "\u{2190} My work" }
                }
                NewExpenseView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewInvoice => rsx! {
            div { key: "{Screen::NewInvoice.key()}-{stamp}",
                NewInvoiceView { port: view.clone(), slug: slug.clone(), kind: new_invoice_preseed.as_ref().map_or_else(|| "receivable".to_owned(), |preseed| preseed.kind.clone()), chart_id: new_invoice_preseed.as_ref().and_then(|preseed| preseed.chart_id.clone()) }
            }
        },
        Screen::Journal => rsx! {
            { lookup("Journal", "Open journal", journal_text, journal_id) }
            if let Some(id) = &open_journal {
                div { key: "{journal_key}",
                    JournalView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Bank => rsx! {
            div { key: "{Screen::Bank.key()}-{stamp}",
                BankView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::BankImport => rsx! {
            div { key: "{Screen::BankImport.key()}-{stamp}",
                BankImportView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payments => rsx! {
            div { key: "{Screen::Payments.key()}-{stamp}",
                PaymentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payment => rsx! {
            { lookup("Payment", "Open payment", payment_text, payment_id) }
            if let Some(id) = &open_payment {
                div { key: "{payment_key}",
                    PaymentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Refunds => rsx! {
            div { key: "{Screen::Refunds.key()}-{stamp}",
                RefundsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Refund => rsx! {
            { lookup("Refund", "Open refund", refund_text, refund_id) }
            if let Some(id) = &open_refund {
                div { key: "{refund_key}",
                    RefundView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::AccrualSchedule => rsx! {
            { lookup("Accrual schedule", "Open accrual schedule", accrual_schedule_text, accrual_schedule_id) }
            if let Some(id) = &open_accrual_schedule {
                div { key: "{accrual_schedule_key}",
                    AccrualScheduleView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_schedule_section.clone() }
                }
            }
        },
        Screen::AccrualRun => rsx! {
            { lookup("Accrual run", "Open accrual run", accrual_run_text, accrual_run_id) }
            if let Some(id) = &open_accrual_run {
                div { key: "{accrual_run_key}",
                    AccrualRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_run_section.clone() }
                }
            }
        },
        Screen::GroupSource => rsx! {
            { lookup("Retained group journal", "Open retained group journal", group_source_text, group_source_id) }
            if let Some(id) = &open_group_source {
                div { key: "{group_source_key}",
                    GroupSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_source_section.clone(), edition: open_group_source_edition.clone() }
                }
            }
        },
        Screen::CashForecast => rsx! {
            { cash_forecast_lookup(cash_forecast_text, cash_forecast_id, cash_forecast_chart, cash_forecast_as_of) }
            if let Some(id) = &open_cash_forecast {
                div { key: "{cash_forecast_key}",
                    CashForecastView { port: view.clone(), slug: slug.clone(), id: id.clone(), chart_id: open_cash_forecast_chart.clone(), as_of: open_cash_forecast_as_of.clone() }
                }
            }
        },
        Screen::TaxEntry => rsx! {
            { lookup("Tax entry", "Open tax entry", tax_entry_text, tax_entry_id) }
            if let Some(id) = &open_tax_entry {
                div { key: "{tax_entry_key}",
                    TaxEntryView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_entry_section.clone() }
                }
            }
        },
        Screen::TaxCorrection => rsx! {
            { lookup("VAT correction", "Open VAT correction", tax_correction_text, tax_correction_id) }
            if let Some(id) = &open_tax_correction {
                div { key: "{tax_correction_key}",
                    TaxCorrectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_correction_section.clone() }
                }
            }
        },
        Screen::TaxPackage => rsx! {
            { lookup("Tax package", "Open tax package", tax_package_text, tax_package_id) }
            if let Some(id) = &open_tax_package {
                div { key: "{tax_package_key}",
                    TaxPackageView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_package_section.clone() }
                }
            }
        },
        Screen::StatementSource => rsx! {
            { lookup("Statement sources", "Open statement sources", statement_source_text, statement_source_id) }
            if let Some(id) = &open_statement_source {
                div { key: "{statement_source_key}",
                    StatementSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_statement_source_section.clone() }
                }
            }
        },
        Screen::BusinessBill => rsx! {
            { lookup("Business bill", "Open business bill", business_bill_text, business_bill_id) }
            if let Some(id) = &open_business_bill {
                div { key: "{business_bill_key}",
                    BusinessBillView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_business_bill_section.clone() }
                }
            }
        },
        Screen::BusinessContract => rsx! {
            { lookup("Business contract", "Open business contract", business_contract_text, business_contract_id) }
            if let Some(id) = &open_business_contract {
                div { key: "{business_contract_key}",
                    BusinessContractView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_business_contract_section.clone() }
                }
            }
        },
        Screen::BankMatchGroup => rsx! {
            { lookup("Bank match group", "Open bank match group", bank_match_group_text, bank_match_group_id) }
            if let Some(id) = &open_bank_match_group {
                div { key: "{bank_match_group_key}",
                    BankMatchGroupView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_match_group_section.clone() }
                }
            }
        },
        Screen::CollectionCase => rsx! {
            { lookup("Collection case", "Open collection case", collection_case_text, collection_case_id) }
            if let Some(id) = &open_collection_case {
                div { key: "{collection_case_key}",
                    CollectionCaseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_collection_case_section.clone() }
                }
            }
        },
        Screen::StatementPackage => match access_now {
            AccessGate::Revoked => rsx! {
                div { class: "fin-card", role: "alert",
                    p { class: "fin-muted", "{CHANGED}" }
                }
            },
            AccessGate::Unselected => rsx! {
                div { key: "{access_key}",
                    RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone(), next: access_next.clone(), changed: false }
                }
            },
            AccessGate::Checking => rsx! {
                p { class: "fin-muted", "Checking access\u{2026}" }
            },
            AccessGate::Unavailable => rsx! {
                p { class: "fin-muted", role: "alert", "{FAIL}" }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| access_retry.call(()), "Check again" }
            },
            AccessGate::Live => rsx! {
                div { class: "fin-void-actions",
                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| statement_package_back_cb.call(()), "Back to reports" }
                }
                { lookup("Statement package", "Open statement package", statement_package_text, statement_package_id) }
                if let Some(id) = &open_statement_package {
                    div { key: "{statement_package_key}",
                        StatementPackageView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_statement_package_section.clone() }
                    }
                }
            },
        },
        Screen::ThaiDocument => rsx! {
            { lookup("Thai document", "Open Thai document", thai_document_text, thai_document_id) }
            if let Some(id) = &open_thai_document {
                div { key: "{thai_document_key}",
                    ThaiDocumentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_thai_document_section.clone() }
                }
            }
        },
        Screen::BankTransaction => rsx! {
            { lookup("Bank transaction", "Open bank transaction", bank_transaction_text, bank_transaction_id) }
            if let Some(id) = &open_bank_transaction {
                div { key: "{bank_transaction_key}",
                    BankTransactionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_transaction_section.clone() }
                }
            }
        },
        Screen::BankStatement => match access_now {
            AccessGate::Revoked => rsx! {
                div { class: "fin-card", role: "alert",
                    p { class: "fin-muted", "{CHANGED}" }
                }
            },
            AccessGate::Unselected => rsx! {
                div { key: "{access_key}",
                    RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone(), next: access_next.clone(), changed: false }
                }
            },
            AccessGate::Checking => rsx! {
                p { class: "fin-muted", "Checking access\u{2026}" }
            },
            AccessGate::Unavailable => rsx! {
                p { class: "fin-muted", role: "alert", "{FAIL}" }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| access_retry.call(()), "Check again" }
            },
            AccessGate::Live => rsx! {
                { lookup("Bank statement", "Open bank statement", bank_statement_text, bank_statement_id) }
                if let Some(id) = &open_bank_statement {
                    div { key: "{bank_statement_key}",
                        BankStatementView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_statement_section.clone() }
                    }
                }
            },
        },
        Screen::BankProfile => rsx! {
            { lookup("Bank profile", "Open bank profile", bank_profile_text, bank_profile_id) }
            if let Some(id) = &open_bank_profile {
                div { key: "{bank_profile_key}",
                    BankProfileView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_profile_section.clone() }
                }
            }
        },
        Screen::FinanceRecognition => rsx! {
            { lookup("Finance recognition", "Open finance recognition", finance_recognition_text, finance_recognition_id) }
            if let Some(id) = &open_finance_recognition {
                div { key: "{finance_recognition_key}",
                    FinanceRecognitionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_finance_recognition_section.clone() }
                }
            }
        },
        Screen::Reports => match access_now {
            AccessGate::Revoked => rsx! {
                div { class: "fin-card", role: "alert",
                    p { class: "fin-muted", "{CHANGED}" }
                }
            },
            AccessGate::Unselected => rsx! {
                div { key: "{access_key}",
                    RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone(), next: access_next.clone(), changed: false }
                }
            },
            AccessGate::Checking => rsx! {
                p { class: "fin-muted", "Checking access\u{2026}" }
            },
            AccessGate::Unavailable => rsx! {
                p { class: "fin-muted", role: "alert", "{FAIL}" }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| access_retry.call(()), "Check again" }
            },
            AccessGate::Live => rsx! {
                div { key: "{Screen::Reports.key()}-{stamp}",
                    ReportsView { port: view.clone(), slug: slug.clone() }
                }
            },
        },
        Screen::Sales => rsx! {
            div { key: "{Screen::Sales.key()}-{stamp}",
                SalesView { port: view.clone(), slug: slug.clone(), tab: open_sales_tab.clone(), on_tab: sales_tab_cb, on_receipt: Some(sales_receipt_cb) }
            }
        },
        Screen::SalesSettings => rsx! {
            div { key: "{Screen::SalesSettings.key()}-{stamp}",
                SalesSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Setup => rsx! {
            div { key: "{Screen::Setup.key()}-{stamp}",
                SetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Books => rsx! {
            div { key: "{Screen::Books.key()}-{stamp}",
                BooksView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TaxPackages => rsx! {
            div { key: "{Screen::TaxPackages.key()}-{stamp}",
                TaxPackagesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesReceipt => match access_now {
            AccessGate::Revoked => rsx! {
                div { class: "fin-card", role: "alert",
                    p { class: "fin-muted", "{CHANGED}" }
                }
            },
            AccessGate::Unselected => rsx! {
                div { key: "{access_key}",
                    RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone(), next: access_next.clone(), changed: false }
                }
            },
            AccessGate::Checking => rsx! {
                p { class: "fin-muted", "Checking access\u{2026}" }
            },
            AccessGate::Unavailable => rsx! {
                p { class: "fin-muted", role: "alert", "{FAIL}" }
                button { class: "fin-btn fin-btn-ghost", onclick: move |_| access_retry.call(()), "Check again" }
            },
            AccessGate::Live => rsx! {
                div { class: "fin-void-actions",
                    button { class: "fin-btn fin-btn-ghost", onclick: move |_| sales_receipt_back_cb.call(()), "Back to sales receipts" }
                }
                { lookup("Sales receipt", "Open sales receipt", sales_receipt_text, sales_receipt_id) }
                if let Some(id) = &open_sales_receipt {
                    div { key: "{sales_receipt_key}",
                        SalesReceiptView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            },
        },
        Screen::App => rsx! {
            div { key: "{Screen::App.key()}-{stamp}",
                AppView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::FixedAssets => rsx! {
            div { key: "{Screen::FixedAssets.key()}-{stamp}",
                FixedAssetsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::FixedAsset => rsx! {
            { lookup("Fixed asset", "Open fixed asset", fixed_asset_text, fixed_asset_id) }
            if let Some(id) = &open_fixed_asset {
                div { key: "{fixed_asset_key}",
                    FixedAssetView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PeriodClose => rsx! {
            { lookup("Period close", "Open period close", period_close_text, period_close_id) }
            if let Some(id) = &open_period_close {
                div { key: "{period_close_key}",
                    PeriodCloseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_period_close_section.clone() }
                }
            }
        },
        Screen::AssetPolicy => rsx! {
            { lookup("Asset policy", "Open asset policy", asset_policy_text, asset_policy_id) }
            if let Some(id) = &open_asset_policy {
                div { key: "{asset_policy_key}",
                    AssetPolicyView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_asset_policy_section.clone() }
                }
            }
        },
        Screen::GroupOwnership => rsx! {
            { lookup("Ownership evidence", "Open ownership evidence", group_ownership_text, group_ownership_id) }
            if let Some(id) = &open_group_ownership {
                div { key: "{group_ownership_key}",
                    GroupOwnershipView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_ownership_section.clone() }
                }
            }
        },
        Screen::FinanceAccount => rsx! {
            { lookup("Chart account", "Open chart account", finance_account_text, finance_account_id) }
            if let Some(id) = &open_finance_account {
                div { key: "{finance_account_key}",
                    FinanceAccountView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_finance_account_section.clone() }
                }
            }
        },
        Screen::FinanceReportRow => rsx! {
            { lookup("Report row", "Open report row", finance_report_row_text, finance_report_row_id) }
            if let Some(id) = &open_finance_report_row {
                div { key: "{finance_report_row_key}",
                    FinanceReportRowView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_finance_report_row_section.clone() }
                }
            }
        },
        Screen::FinanceObligation => rsx! {
            { lookup("Finance obligation", "Open finance obligation", finance_obligation_text, finance_obligation_id) }
            if let Some(id) = &open_finance_obligation {
                div { key: "{finance_obligation_key}",
                    FinanceObligationView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_finance_obligation_section.clone() }
                }
            }
        },
        Screen::GroupEdition => rsx! {
            { lookup("Group edition", "Open group edition", group_edition_text, group_edition_id) }
            if let Some(id) = &open_group_edition {
                div { key: "{group_edition_key}",
                    GroupEditionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_edition_section.clone() }
                }
            }
        },
        Screen::SupplierBatch => rsx! {
            { lookup("Supplier batch", "Open supplier batch", supplier_batch_text, supplier_batch_id) }
            if let Some(id) = &open_supplier_batch {
                div { key: "{supplier_batch_key}",
                    SupplierBatchView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::BankMatchReview => rsx! {
            { lookup("Bank match review", "Open bank match review", bank_match_text, bank_match_id) }
            if let Some(id) = &open_bank_match {
                div { key: "{bank_match_key}",
                    BankMatchReviewView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::AgingBucket => rsx! {
            { aging_bucket_lookup(aging_bucket_text, aging_bucket_id) }
            if let Some(id) = &open_aging_bucket {
                div { key: "{aging_bucket_key}",
                    AgingBucketView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_aging_bucket_section.clone() }
                }
            }
        },
        Screen::Intercompany => rsx! {
            { lookup("Intercompany transaction", "Open intercompany transaction", intercompany_text, intercompany_id) }
            if let Some(id) = &open_intercompany {
                div { key: "{intercompany_key}",
                    IntercompanyView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_intercompany_section.clone() }
                }
            }
        },
        Screen::ConsolidationElimination => rsx! {
            { lookup("Consolidation elimination", "Open consolidation elimination", consolidation_elimination_text, consolidation_elimination_id) }
            if let Some(id) = &open_consolidation_elimination {
                div { key: "{consolidation_elimination_key}",
                    ConsolidationEliminationView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_consolidation_elimination_section.clone() }
                }
            }
        },
        Screen::GroupAcquisition => rsx! {
            { lookup("Acquisition evidence", "Open acquisition evidence", group_acquisition_text, group_acquisition_id) }
            if let Some(id) = &open_group_acquisition {
                div { key: "{group_acquisition_key}",
                    GroupAcquisitionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_acquisition_section.clone() }
                }
            }
        },
        Screen::GroupPair => rsx! {
            { lookup("Paired company documents", "Open paired company documents", group_pair_text, group_pair_id) }
            if let Some(id) = &open_group_pair {
                div { key: "{group_pair_key}",
                    GroupPairView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_pair_section.clone() }
                }
            }
        },
        Screen::AssetPolicyRun => rsx! {
            { lookup("Asset policy run", "Open asset policy run", asset_policy_run_text, asset_policy_run_id) }
            if let Some(id) = &open_asset_policy_run {
                div { key: "{asset_policy_run_key}",
                    AssetPolicyRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_asset_policy_run_section.clone() }
                }
            }
        },
        Screen::Instrument => rsx! {
            { lookup("Instrument", "Open instrument", instrument_text, instrument_id) }
            if let Some(id) = &open_instrument {
                div { key: "{instrument_key}",
                    InstrumentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_instrument_section.clone() }
                }
            }
        },
        Screen::InstrumentRun => rsx! {
            { lookup("Instrument run", "Open instrument run", instrument_run_text, instrument_run_id) }
            if let Some(id) = &open_instrument_run {
                div { key: "{instrument_run_key}",
                    InstrumentRunView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::CalculationRun => rsx! {
            { lookup("Calculation run", "Open calculation run", calculation_run_text, calculation_run_id) }
            if let Some(id) = &open_calculation_run {
                div { key: "{calculation_run_key}",
                    CalculationRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_calculation_run_section.clone() }
                }
            }
        },
        Screen::Expense => rsx! {
            { lookup("Expense", "Open expense", expense_text, expense_id) }
            if let Some(id) = &open_expense {
                div { key: "{expense_key}",
                    ExpenseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_expense_section.clone() }
                }
            }
        },
        Screen::SupplierBatches => rsx! {
            div { key: "{Screen::SupplierBatches.key()}-{stamp}",
                SupplierBatchesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::BookAdjustments => rsx! {
            div { key: "{Screen::BookAdjustments.key()}-{stamp}",
                BookAdjustmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Engines => rsx! {
            div { key: "{Screen::Engines.key()}-{stamp}",
                EnginesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DueDrafts => rsx! {
            div { key: "{Screen::DueDrafts.key()}-{stamp}",
                DueDraftsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Collections => rsx! {
            div { key: "{Screen::Collections.key()}-{stamp}",
                CollectionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Contracts => rsx! {
            div { key: "{Screen::Contracts.key()}-{stamp}",
                ContractsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Instruments => rsx! {
            div { key: "{Screen::Instruments.key()}-{stamp}",
                InstrumentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::GroupFinance => rsx! {
            div { key: "{Screen::GroupFinance.key()}-{stamp}",
                GroupFinanceView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::GroupEditions => rsx! {
            div { key: "{Screen::GroupEditions.key()}-{stamp}",
                GroupEditionsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ThaiTax => rsx! {
            div { key: "{Screen::ThaiTax.key()}-{stamp}",
                ThaiTaxView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExpenseSetup => rsx! {
            div { key: "{Screen::ExpenseSetup.key()}-{stamp}",
                ExpenseSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == context.company() => rsx! {
                    div { key: "{role_choice_key(&stamp, role)}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "fin-card", aria_label: "Finance work role link unavailable",
                            h2 { class: "fin-h2", "Work role link unavailable" }
                            p { class: "fin-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
        Screen::Launch => rsx! {
            match &launch_now {
                Some(launch) if launch.company == context.company() => rsx! {
                    div { key: "{launch_key(&stamp, launch)}",
                        LaunchView { port: RoleWrap(role_port.clone()), company: launch.company.clone(), next: launch.next.clone(), changed: launch.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::Launch.key()}",
                        section { class: "fin-card", aria_label: "Finance work role link unavailable",
                            h2 { class: "fin-h2", "Work role link unavailable" }
                            p { class: "fin-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
        }
    };
    rsx! {
        nav { class: "fin-tabs", aria_label: "Finance screens",
            onkeydown: move |evt| {
                let key = evt.key();
                let current = *tab_focus.read();
                if let Some(i) = rove(current, SCREEN_TAB_IDS.len(), &key) {
                    evt.prevent_default();
                    tab_focus.set(i);
                    focus_id(SCREEN_TAB_IDS[i]);
                }
            },
            for (i, tab) in Screen::all().into_iter().enumerate() {
                button {
                    key: "{tab.key()}",
                    id: SCREEN_TAB_IDS[i],
                    class: if tab == active { "fin-tab fin-tab-active" } else { "fin-tab" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onfocus: move |_| tab_focus.set(i),
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::{
        AccessGate, AccessResult, AccessTag, AppView, Entry, FinancePort, Gate, Link, Port, RET_DEFAULT, SCREEN_TAB_IDS, Screen,
        NewInvoicePreseed, accrual_section, access_clears, access_gate, clean_aging_bucket_id, clean_id, detail_key, detail_stamp,
        entry_for, expense_ret_href, first_use_reports_target, follow,
        new_invoice_preseed_from_raw,
        gate, id_ok, launch_key, pct_decode, port_scope, ret_filters, role_choice_key, rove,
        sensitive_screen,
    };
    use crate::role_choice::{RoleEntry, RoleError, RoleList, RoleOption};
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::{Element, Key, NamedKey, Props, VirtualDom, dioxus_signals, dioxus_vdom, rsx};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 74);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("INV-1"));
        assert!(id_ok("  INV-1  "));
        assert!(id_ok("journal:2026.01_1"));
        assert!(id_ok(&"x".repeat(128)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("INV\n1"));
        assert!(!id_ok("INV 1"));
        assert!(!id_ok("INV/1"));
        assert!(!id_ok(&"x".repeat(129)));
        assert_eq!(clean_id("  INV-1  ").as_deref(), Some("INV-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("INV 1"), None);
        assert_eq!(clean_id(&"x".repeat(129)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/journal/jrn-1".to_owned())),
            Entry::Link(Link::Journal("jrn-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/payment/pay-1".to_owned())),
            Entry::Link(Link::Payment("pay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/refund/ref-1".to_owned())),
            Entry::Link(Link::Refund("ref-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1?tab=pay".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn record_catch_all_renders_empty_only_in_matching_workspace() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record".to_owned())),
            Entry::EmptyRecord
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/anything/at/all".to_owned())
            ),
            Entry::EmptyRecord
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/bangkok/@record/nope".to_owned())
            ),
            Entry::EmptyRecord
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/departments/sales/@record".to_owned())
            ),
            Entry::EmptyRecord
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/bangkok/departments/sales/@record/x"
                        .to_owned()
                )
            ),
            Entry::EmptyRecord
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/@record/x".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/finance/accounting/records/accrual_schedule/sched-1/"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/finance/accounting/records/accrual_schedule/sched-1/history"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/finance/accounting/journals/jrn-1".to_owned())
            ),
            Entry::Link(Link::Journal("jrn-1".to_owned()))
        );
        assert_eq!(follow(&Entry::EmptyRecord, &Entry::EmptyRecord), None);
        let first = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        assert_eq!(follow(&first, &Entry::EmptyRecord), None);
    }

    #[test]
    fn empty_record_renders_inside_shell_with_tabs() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("entry == Entry::EmptyRecord && active == Screen::Home"));
        assert!(mount.contains("EmptyRecordView {}"));
        assert!(mount.contains("fin-tabs"));
        let body_at = mount
            .find("let body = if entry == Entry::EmptyRecord")
            .expect("empty body");
        let empty_at = mount.find("EmptyRecordView {}").expect("empty view");
        let tabs_at = mount.find("fin-tabs").expect("tabs");
        assert!(body_at < empty_at && empty_at < tabs_at);
    }

    #[test]
    fn entry_links_open_accrual_records_with_overview_section() {
        let schedule = Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned());
        let run = Link::AccrualRun("run-1".to_owned(), "overview".to_owned());
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accrual_schedule/sched-1".to_owned())),
            Entry::Link(schedule.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual_schedule/sched-1/overview".to_owned())
            ),
            Entry::Link(schedule.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual-schedule/sched-1/overview".to_owned())
            ),
            Entry::Link(schedule)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accrual_run/run-1".to_owned())),
            Entry::Link(run.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual_run/run-1/overview".to_owned())
            ),
            Entry::Link(run.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual-run/run-1/overview?tab=runs".to_owned())
            ),
            Entry::Link(run)
        );
        assert_eq!(accrual_section("overview").as_deref(), Some("overview"));
        assert_eq!(accrual_section("bogus"), None);
        assert_eq!(accrual_section(""), None);
        assert_eq!(accrual_section(" overview"), None);
    }

    #[test]
    fn entry_fails_closed_on_accrual_cross_tenant_or_unknown_section() {
        for raw in [
            "/finance/other/accrual_schedule/sched-1/overview",
            "/finance/other/accrual_schedule/sched-1",
            "/finance/other/accrual_run/run-1/overview",
            "/finance/other/accrual_run/run-1",
            "/finance/acme/accrual_schedule/sched-1/bogus",
            "/finance/acme/accrual_schedule/sched-1/",
            "/finance/acme/accrual_schedule/sched-1/overview/extra",
            "/finance/acme/accrual_run/run-1/history",
            "/finance/acme/accrual_run/run-1/overview/",
            "/finance/acme/accrual_run/has space/overview",
            "/finance/acme/accrual_schedule//overview",
            "/finance/acme/invoice/inv-1/overview",
            "/finance/acme/bogus/record-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/finance/acme/accrual_run/{}/overview", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn accrual_section_navigation_switches_screens_and_fails_closed() {
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let schedule = entry_for(
            "acme",
            Some("/finance/acme/accrual_schedule/sched-1/overview".to_owned()),
        );
        let run = entry_for(
            "acme",
            Some("/finance/acme/accrual_run/run-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &schedule),
            Some((
                Screen::AccrualSchedule,
                Some(Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&schedule, &run),
            Some((
                Screen::AccrualRun,
                Some(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&schedule, &schedule), None);
        let foreign = entry_for(
            "acme",
            Some("/finance/other/accrual_run/run-1/overview".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&schedule, &foreign), None);
        assert_eq!(
            follow(&foreign, &run),
            Some((
                Screen::AccrualRun,
                Some(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn accrual_views_render_record_sections_through_typed_port() {
        let source = include_str!("finance.rs");
        let schedule_at = source.find("fn AccrualScheduleView").expect("schedule view");
        let schedule_view = &source[schedule_at..];
        let schedule_end = schedule_view.find("fn AccrualRunView").expect("run view");
        assert!(schedule_view[..schedule_end]
            .contains("AccrualScheduleRecordSection(port.0, slug, id, Some(section))"));
        let run_at = source.find("fn AccrualRunView").expect("run view");
        let run_view = &source[run_at..];
        let run_end = run_view.find("#[cfg(test)]").expect("tests");
        assert!(
            run_view[..run_end].contains("AccrualRunRecordSection(port.0, slug, id, Some(section))")
        );
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::AccrualSchedule =>"));
        assert!(mount.contains("Screen::AccrualRun =>"));
        assert!(mount.contains("AccrualScheduleView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_schedule_section.clone() }"));
        assert!(mount.contains("AccrualRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_run_section.clone() }"));
        assert!(mount.contains("Entry::Link(Link::AccrualSchedule(id, section))"));
        assert!(mount.contains("Entry::Link(Link::AccrualRun(id, section))"));
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance//acme/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/finance/acme/journal/{}", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn launch_deep_link_validates_company_slug_and_safe_next() {
        let next = "%2Fholdings%2Facme%2Ffinance%2Finvoice%2Finv-1";
        let launch = Entry::Link(Link::Launch(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/finance/invoice/inv-1".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for("acme", Some(format!("/launch?companyId=co-acme&next={next}"))),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/holdings/acme/launch?companyId=co-acme&next={next}"))
            ),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/finance/invoice/inv-1".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: false,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/finance/invoice/inv-1".to_owned(),
                changed: true,
            }))
        );
        for raw in [
            "/launch".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/launch/extra?companyId=co-acme&next={next}"),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome".to_owned(),
            "/holdings/other/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/launch/extra?companyId=co-acme&next={next}"),
            format!("/holdings/%61cme/launch?companyId=co-acme&next={next}"),
            format!("/finance/acme/launch?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed launch link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for("", Some(format!("/launch?companyId=co-acme&next={next}"))),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &launch),
            Some((
                Screen::Launch,
                Some(Link::Launch(RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/finance/invoice/inv-1".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&launch, &launch), None);
        assert_eq!(
            follow(&launch, &entry_for("acme", Some("/finance/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::Launch));
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::Launch.key(), "fin-launch");
        assert_eq!(Screen::Launch.label(), "Launch");
        assert_eq!(Screen::RoleChoice.key(), "fin-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let role = RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        };
        assert_ne!(launch_key("port", &role), launch_key("other-port", &role));
        assert_ne!(launch_key("port", &role), role_choice_key("port", &role));
        let source = include_str!("finance.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry"));
        assert!(production.contains("fn LaunchView"));
        assert!(production.contains("selected_still_valid(list, &company)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("launch.company == context.company()"));
        assert!(mount.contains("role.company == context.company()"));
        assert!(mount.contains("LaunchView"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let launch_at = mount
            .find("launch.company == context.company()")
            .expect("launch gate");
        assert!(gate_at < launch_at);
    }

    #[test]
    fn role_confirm_delegates_selection_and_storage_before_navigation() {
        let source = include_str!("finance.rs");
        let start = source.find("fn RoleChoiceView").expect("role choice view");
        let rest = &source[start..];
        let view = &rest[..rest.find("fn LaunchView").expect("launch view")];
        let select_at = view
            .find("select_and_store_validated(&*confirm_port, &confirm_company, &picked)")
            .expect("store validated");
        let ok_at = view.find("Ok(selected) => {").expect("selected branch");
        assert!(view.contains("landing_path(&confirm_company, &confirm_next, &selected.href)"));
        assert!(!view.contains("launch_path(&confirm_company, &confirm_next)"));
        assert!(!view.contains("confirm_port.select("));
        assert!(!view.contains("Ok(_) => {"));
        let go_at = view.find("go(&path);").expect("navigate");
        assert!(select_at < ok_at && ok_at < go_at);
        assert_eq!(
            view.matches("select_and_store_validated(&*confirm_port, &confirm_company, &picked)")
                .count(),
            1
        );
        assert!(view.contains("if !pick_valid {"));
        assert!(view.contains("Err(RoleError::Conflict(_)) => {"));
    }

    #[test]
    fn entry_section_links_open_matching_launcher_screens() {
        assert_eq!(
            entry_for("acme", Some("/finance/acme/today".to_owned())),
            Entry::Section(Screen::Today)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoices".to_owned())),
            Entry::Section(Screen::Invoices)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoices?status=draft".to_owned())),
            Entry::Section(Screen::Invoices)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting?status=draft".to_owned())),
            Entry::Section(Screen::Journals)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/payments".to_owned())),
            Entry::Section(Screen::Payments)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bank".to_owned())),
            Entry::Section(Screen::Bank)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/other/today".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/close".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn expense_new_deep_links_open_creation_in_the_matching_workspace() {
        let created = Entry::Section(Screen::NewExpense);
        for raw in [
            "/holdings/acme/finance/documents/expenses/new",
            "/holdings/acme/finance/documents/expenses/new?from=work",
            "/finance/acme/documents/expenses/new",
            "/finance/acme/documents/expenses/new#merchant",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                created,
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &created),
            Some((Screen::NewExpense, None))
        );
        assert_eq!(follow(&created, &created), None);
        assert_eq!(
            follow(&created, &nav),
            Some((Screen::Home, None))
        );
    }

    #[test]
    fn expense_new_scoped_holdings_deep_links_open_in_matching_workspace() {
        let created = Entry::Section(Screen::NewExpense);
        for raw in [
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new?from=work",
            "/holdings/acme/branches/bangkok/finance/documents/expenses/new",
            "/holdings/acme/departments/sales/finance/documents/expenses/new",
            "/holdings/acme/@record/finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/@record/finance/documents/expenses/new",
            "/holdings/acme/departments/sales/@record/finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/documents/expenses/new",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                created,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/branches/bangkok/departments/sales/finance/documents/expenses/new",
            "/holdings/acme/branches//finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments//finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/other/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new/extra",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/documents/expenses/new".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//documents/expenses/new".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/bangkok/sales/documents/expenses/new".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/bangkok/departments/sales/finance/documents"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let scoped = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&nav, &scoped), Some((Screen::NewExpense, None)));
    }

    #[test]
    fn expense_new_deep_link_fails_closed_on_cross_tenant_or_malformed_paths() {
        for raw in [
            "/holdings/other/finance/documents/expenses/new",
            "/holdings/other/@record/finance/documents/expenses/new",
            "/finance/other/documents/expenses/new",
            "/finance/acme/documents/expenses/new/",
            "/holdings/acme/finance/documents/expenses/new/",
            "/holdings/acme/finance/documents/expenses/new/extra",
            "/finance/acme/documents/expenses/new/extra",
            "/finance/acme/documents/expenses/%6eew",
            "/holdings/acme/finance/documents/expenses/%6eew",
            "/finance/acme/documents/expenses",
            "/holdings/acme/finance/documents/expenses",
            "/finance/acme/documents/other/new",
            "/holdings/acme/finance/documents/other/new",
            "/holdings//finance/documents/expenses/new",
            "/finance//acme/documents/expenses/new",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/documents/expenses/New".to_owned())
            ),
            Entry::Link(Link::Expense("New".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/documents/expenses/e-1/overview".to_owned())
            ),
            Entry::Link(Link::Expense("e-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/documents/expenses/e-1/overview".to_owned())
            ),
            Entry::Link(Link::Expense("e-1".to_owned(), "overview".to_owned()))
        );
        let created = entry_for(
            "acme",
            Some("/finance/acme/documents/expenses/new".to_owned()),
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/finance/documents/expenses/new".to_owned()),
        );
        assert_eq!(follow(&created, &foreign), None);
        assert_eq!(
            follow(&foreign, &created),
            Some((Screen::NewExpense, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/sales/documents/expenses/new".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/documents".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn expense_new_holdings_documents_unknown_kind_fails_closed_not_nav() {
        for raw in [
            "/holdings/acme/finance/documents/other/new",
            "/holdings/acme/finance/documents/other",
            "/holdings/acme/finance/documents/other/new/extra",
            "/holdings/acme/finance/documents/expenses2/new",
            "/holdings/other/finance/documents/other/new",
            "/holdings/acme/finance/documents//new",
            "/holdings/acme/finance/documents/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/documents".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/documents/expenses/new".to_owned())
            ),
            Entry::Section(Screen::NewExpense)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/documents/other/new".to_owned())
                )
            ),
            None
        );
    }

    #[test]
    fn expense_record_legacy_links_open_expense_in_matching_workspace() {
        let plain = Entry::Link(Link::Expense(
            "exp-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/documents/expenses/exp-1",
            "/holdings/acme/finance/documents/expenses/exp-1/overview",
            "/holdings/acme/finance/documents/expenses/exp-1?from=work",
            "/holdings/acme/@record/finance/documents/expenses/exp-1",
            "/holdings/acme/@record/finance/documents/expenses/exp-1/overview",
            "/holdings/acme/branches/bangkok/finance/documents/expenses/exp-1",
            "/holdings/acme/departments/sales/finance/documents/expenses/exp-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/exp-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/documents/expenses/exp-1",
            "/finance/acme/documents/expenses/exp-1",
            "/finance/acme/documents/expenses/exp-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                plain,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some((Screen::Expense, Some(Link::Expense("exp-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/documents/expenses/new".to_owned())
            ),
            Entry::Section(Screen::NewExpense)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/documents/expenses/new".to_owned())
            ),
            Entry::Section(Screen::NewExpense)
        );
    }

    #[test]
    fn expense_record_links_fail_closed_on_bad_id_section_or_cross_company() {
        for raw in [
            "/holdings/other/finance/documents/expenses/exp-1",
            "/holdings/other/@record/finance/documents/expenses/exp-1",
            "/holdings/other/branches/bangkok/finance/documents/expenses/exp-1",
            "/finance/other/documents/expenses/exp-1",
            "/holdings/acme/finance/documents/expenses/exp 1",
            "/holdings/acme/finance/documents/expenses/exp-1/history",
            "/holdings/acme/finance/documents/expenses/exp-1/overview/extra",
            "/holdings/acme/finance/documents/expenses/",
            "/finance/acme/documents/expenses/exp 1",
            "/finance/acme/documents/expenses/exp-1/history",
            "/finance/acme/documents/expenses/new/overview",
            "/finance/acme/documents/expenses/new/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings/acme/finance/documents/expenses/exp-1".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn expense_record_mounts_once_through_section_view() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn ExpenseView").expect("expense view");
        let view = &source[view_at..view_at + 300];
        assert!(view.contains("ExpenseRecordSection(port.0, slug, id, Some(section))"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount_end = source.find("#[cfg(test)]").expect("tests");
        let mount = &source[start..mount_end];
        assert_eq!(mount.matches("Screen::Expense =>").count(), 1);
        assert!(mount.contains(
            "ExpenseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_expense_section.clone() }"
        ));
        assert!(mount.contains("{expense_key}"));
        assert!(mount.contains("Link::Expense(id, section)"));
    }

    #[test]
    fn expense_new_view_opens_only_after_gate_with_context_and_no_write() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn NewExpenseView").expect("expense view");
        let view = &source[view_at..];
        let view_end = view.find("fn JournalView").expect("journal view");
        let view = &view[..view_end];
        assert!(view.contains("ExpenseNew(port.0, slug)"));
        assert!(!view.contains("writes nothing"));
        assert!(!view.contains("Create expense"));
        assert!(!view.contains("spawn("));
        assert!(!view.contains(".post("));
        assert!(!view.contains("HttpFinancePort"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::NewExpense =>").expect("expense screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Gate::SignInRequired"));
        assert!(mount.contains(
            "NewExpenseView { port: view.clone(), slug: slug.clone() }"
        ));
        assert!(mount.contains("{Screen::NewExpense.key()}-{stamp}"));
        assert!(mount.contains("Entry::Section(screen) => *screen"));
    }

    #[test]
    fn section_navigation_switches_screens_and_back_returns_home() {
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let today = entry_for("acme", Some("/finance/acme/today".to_owned()));
        let bank = entry_for("acme", Some("/finance/acme/bank".to_owned()));
        assert_eq!(follow(&nav, &today), Some((Screen::Today, None)));
        assert_eq!(follow(&today, &bank), Some((Screen::Bank, None)));
        assert_eq!(follow(&bank, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&today, &today), None);
        let foreign = entry_for("acme", Some("/finance/other/bank".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&today, &foreign), None);
        let invoice = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        assert_eq!(
            follow(&today, &invoice),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))))
        );
    }

    #[test]
    fn holdings_journal_record_links_open_typed_journal_in_matching_workspace() {
        let journal = Entry::Link(Link::Journal("jrn-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/journals/jrn-1",
            "/holdings/acme/finance/accounting/journals/jrn-1?tab=lines",
            "/holdings/acme/finance/accounting/journals/jrn-1/overview",
            "/holdings/acme/@record/finance/accounting/journals/jrn-1",
            "/holdings/acme/@record/finance/accounting/journals/jrn-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), journal, "{raw}");
        }
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let linked = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/journals/jrn-1".to_owned()),
        );
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::Journal,
                Some(Link::Journal("jrn-1".to_owned()))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        for raw in [
            "/holdings/other/finance/accounting/journals/jrn-1",
            "/holdings/other/@record/finance/accounting/journals/jrn-1",
            "/holdings/acme/branches/bangkok/finance/accounting/journals/jrn-1",
            "/holdings/acme/departments/sales/finance/accounting/journals/jrn-1",
            "/holdings/acme/finance/accounting/journals/has space",
            "/holdings/acme/finance/accounting/journals/",
            "/holdings/acme/finance/accounting/journals/jrn-1/bogus",
            "/holdings/acme/finance/accounting/journals/jrn-1/overview/extra",
            "/holdings/acme/finance/accounting/journals/jrn-1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/journals/{}",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/journals/jrn-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/accounting/journals".to_owned())),
            Entry::Nav
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/finance/accounting/journals/jrn-1".to_owned()),
        );
        assert_eq!(follow(&nav, &foreign), None);
        assert_eq!(follow(&foreign, &linked), Some((
            Screen::Journal,
            Some(Link::Journal("jrn-1".to_owned()))
        )));
    }

    #[test]
    fn holdings_fixed_asset_record_links_open_typed_asset_in_matching_workspace() {
        let asset = Entry::Link(Link::FixedAsset("ast-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/assets/ast-1",
            "/holdings/acme/finance/accounting/assets/ast-1?tab=events",
            "/holdings/acme/finance/accounting/assets/ast-1/overview",
            "/holdings/acme/@record/finance/accounting/assets/ast-1",
            "/holdings/acme/@record/finance/accounting/assets/ast-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), asset, "{raw}");
        }
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let linked = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/assets/ast-1".to_owned()),
        );
        assert_eq!(
            follow(&nav, &linked),
            Some((
                Screen::FixedAsset,
                Some(Link::FixedAsset("ast-1".to_owned()))
            ))
        );
        assert_eq!(follow(&linked, &linked), None);
        for raw in [
            "/holdings/other/finance/accounting/assets/ast-1",
            "/holdings/other/@record/finance/accounting/assets/ast-1",
            "/holdings/acme/branches/bangkok/finance/accounting/assets/ast-1",
            "/holdings/acme/departments/sales/finance/accounting/assets/ast-1",
            "/holdings/acme/finance/accounting/assets/has space",
            "/holdings/acme/finance/accounting/assets/",
            "/holdings/acme/finance/accounting/assets/ast-1/bogus",
            "/holdings/acme/finance/accounting/assets/ast-1/overview/extra",
            "/holdings/acme/finance/accounting/assets/ast-1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/assets/{}",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/assets/ast-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/accounting/assets".to_owned())),
            Entry::Section(Screen::FixedAssets)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/fixed-assets".to_owned())),
            Entry::Section(Screen::FixedAssets)
        );
        assert_eq!(
            follow(&nav, &Entry::Section(Screen::FixedAssets)),
            Some((Screen::FixedAssets, None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/finance/accounting/assets/ast-1".to_owned()),
        );
        assert_eq!(follow(&nav, &foreign), None);
        assert_eq!(follow(&foreign, &linked), Some((
            Screen::FixedAsset,
            Some(Link::FixedAsset("ast-1".to_owned()))
        )));
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_fixed_asset_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_fixed_asset_record(path, slug)"));
        assert!(source.contains("FixedAssetRecord(port.0, slug, id)"));
        assert!(source.contains("FixedAssets(port.0, slug)"));
    }

    #[test]
    fn canonical_report_row_links_open_typed_record_in_the_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/finance_report_row/row-1";
        let row = Entry::Link(Link::FinanceReportRow(
            "row-1".to_owned(),
            "overview".to_owned(),
        ));
        let keyed = Entry::Link(Link::FinanceReportRow(
            "1000".to_owned(),
            "overview".to_owned(),
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}?key=1000"))
            ),
            keyed
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{base}/overview?key=1000"))
            ),
            keyed
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/finance/accounting/records/finance_report_row/snap-1/overview?key=1000".to_owned())
            ),
            keyed
        );
        for raw in [
            format!("{base}?cashFlow=opening"),
            format!("{base}/overview?cashFlow=operating"),
            format!("{base}?key=1000&cashFlow=closing"),
            format!("{base}?key=has%20space"),
            format!("{base}?key=1000&key=2000"),
            format!("{base}?key="),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(entry_for("acme", Some(base.to_owned())), row);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            row
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=rows"))),
            row
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/finance/accounting/records/finance_report_row/row-1/overview".to_owned())),
            row
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/reports".to_owned())),
            Entry::Section(Screen::Reports)
        );
        assert_eq!(
            follow(&Entry::Nav, &row),
            Some((Screen::FinanceReportRow, Some(Link::FinanceReportRow("row-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(follow(&row, &row), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &entry_for("acme", Some(format!("{base}/overview")))),
            Some((Screen::FinanceReportRow, Some(Link::FinanceReportRow("row-1".to_owned(), "overview".to_owned()))))
        );
    }

    #[test]
    fn canonical_report_row_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/other/finance/accounting/records/finance_report_row/row-1",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/history",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/",
            "/holdings/acme/finance/accounting/records/finance_report_row/",
            "/holdings/acme/finance/accounting/records/finance_report_row",
            "/holdings/acme/finance/accounting/records/finance_report_row/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/ row-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_report_row//overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/over%76iew",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_report_row/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::FinanceReportRow, Some(Link::FinanceReportRow("row-1".to_owned(), "overview".to_owned()))))
        );
    }

    #[test]
    fn canonical_report_row_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/finance_report_row/row-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_finance_report_links_open_reports_in_the_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/finance_report/assets";
        let reports = Entry::Section(Screen::Reports);
        assert_eq!(entry_for("acme", Some(base.to_owned())), reports);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            reports
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=rows"))),
            reports
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/reports".to_owned())),
            reports
        );
        assert_eq!(
            follow(&Entry::Nav, &reports),
            Some((Screen::Reports, None))
        );
        assert_eq!(follow(&reports, &reports), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &entry_for("acme", Some(format!("{base}/overview")))),
            Some((Screen::Reports, None))
        );
    }

    #[test]
    fn canonical_finance_report_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_report/assets/overview",
            "/holdings/other/finance/accounting/records/finance_report/assets",
            "/holdings/acme/finance/accounting/records/finance_report/assets/history",
            "/holdings/acme/finance/accounting/records/finance_report/assets/Overview",
            "/holdings/acme/finance/accounting/records/finance_report/assets/overview ",
            "/holdings/acme/finance/accounting/records/finance_report/assets/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_report/assets/overview/",
            "/holdings/acme/finance/accounting/records/finance_report/assets/",
            "/holdings/acme/finance/accounting/records/finance_report/",
            "/holdings/acme/finance/accounting/records/finance_report",
            "/holdings/acme/finance/accounting/records/finance_report/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_report/ assets/overview",
            "/holdings/acme/finance/accounting/records/finance_report/assets /overview",
            "/holdings/acme/finance/accounting/records/finance_report//overview",
            "/holdings/acme/finance/accounting/records/finance_report/ass%2Fets/overview",
            "/holdings/acme/finance/accounting/records/finance_report/assets/over%76iew",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_report/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_report/assets/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Reports, None))
        );
    }

    #[test]
    fn canonical_finance_report_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/finance_report/assets/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_aging_bucket_links_open_accounting_in_the_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1";
        let bucket = Entry::Link(Link::AgingBucket(
            "bucket-1".to_owned(),
            "overview".to_owned(),
        ));
        let accounting = Entry::Section(Screen::Journals);
        assert_eq!(entry_for("acme", Some(base.to_owned())), bucket);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            bucket
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=rows"))),
            bucket
        );
        assert_eq!(
            entry_for(
                "aging_bucket",
                Some("/holdings/aging_bucket/finance/accounting/records/aging_bucket/bucket-1/overview".to_owned())
            ),
            bucket
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting".to_owned())),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &bucket),
            Some((
                Screen::AgingBucket,
                Some(Link::AgingBucket("bucket-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&bucket, &bucket), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &entry_for("acme", Some(format!("{base}/overview")))),
            Some((
                Screen::AgingBucket,
                Some(Link::AgingBucket("bucket-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_aging_bucket(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_aging_bucket(path, slug)"));
        assert!(source.contains("Link::AgingBucket(id.to_owned(), section)"));
        assert!(source.contains("AgingBucketRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_aging_bucket_ninety_plus_opens_and_bad_plus_forms_fail_closed() {
        let plus = Entry::Link(Link::AgingBucket("90+".to_owned(), "overview".to_owned()));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/records/aging_bucket/90+/overview".to_owned())
            ),
            plus
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/records/aging_bucket/90+".to_owned())
            ),
            plus
        );
        for bad in ["90++", "90%", "90%2B", "+90", "90+ "] {
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!(
                        "/holdings/acme/finance/accounting/records/aging_bucket/{bad}/overview"
                    ))
                ),
                Entry::Unavailable,
                "{bad}"
            );
        }
        assert!(clean_aging_bucket_id("90+").is_some());
        assert!(clean_aging_bucket_id("90++").is_none());
        assert!(clean_aging_bucket_id("bucket-1").is_some());
    }

    #[test]
    fn canonical_aging_bucket_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/other/finance/accounting/records/aging_bucket/bucket-1",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/history",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/Overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview ",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview/extra",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview/",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/",
            "/holdings/acme/finance/accounting/records/aging_bucket/",
            "/holdings/acme/finance/accounting/records/aging_bucket",
            "/holdings/acme/finance/accounting/records/aging_bucket/has space/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/ bucket-1/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1 /overview",
            "/holdings/acme/finance/accounting/records/aging_bucket//overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket%2F1/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/aging_bucket/bucket-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/aging_bucket/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::AgingBucket,
                Some(Link::AgingBucket("bucket-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_aging_bucket_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/aging_bucket/bucket-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_trial_balance_links_open_accounting_in_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/trial_balance/acct-1";
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            base.to_owned(),
            format!("{base}/overview"),
            format!("{base}/overview?tab=rows"),
            "/holdings/acme/@record/finance/accounting/records/trial_balance/acct-1/overview".to_owned(),
            "/holdings/acme/@record/finance/accounting/records/trial_balance/acct-1".to_owned(),
            "/holdings/acme/branches/bangkok/finance/accounting/records/trial_balance/acct-1/overview".to_owned(),
            "/holdings/acme/departments/sales/finance/accounting/records/trial_balance/acct-1".to_owned(),
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/trial_balance/acct-1/overview".to_owned(),
            "/holdings/acme/branches/trial_balance/finance/accounting/records/trial_balance/acct-1/overview".to_owned(),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), accounting, "{raw}");
        }
        assert_eq!(
            entry_for(
                "trial_balance",
                Some("/holdings/trial_balance/finance/accounting/records/trial_balance/acct-1/overview".to_owned())
            ),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_trial_balance(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_trial_balance(path, slug)"));
    }

    #[test]
    fn canonical_trial_balance_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/trial_balance/acct-1/overview",
            "/holdings/other/@record/finance/accounting/records/trial_balance/acct-1/overview",
            "/holdings/acme/branches//finance/accounting/records/trial_balance/acct-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/trial_balance/acct-1/overview",
            "/holdings/acme/departments//finance/accounting/records/trial_balance/acct-1/overview",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/history",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/Overview",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/overview ",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/overview/extra",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/overview/",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/",
            "/holdings/acme/finance/accounting/records/trial_balance/",
            "/holdings/acme/finance/accounting/records/trial_balance",
            "/holdings/acme/finance/accounting/records/trial_balance/has space/overview",
            "/holdings/acme/finance/accounting/records/trial_balance/ acct-1/overview",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1 /overview",
            "/holdings/acme/finance/accounting/records/trial_balance//overview",
            "/holdings/acme/finance/accounting/records/trial_balance/acct%2F1/overview",
            "/holdings/acme/finance/accounting/records/trial_balance/acct-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/trial_balance/acct-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/trial_balance/acct-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/trial_balance/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/trial_balance/acct-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/trial_balance/acct-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Journals, None))
        );
    }

    #[test]
    fn canonical_trial_balance_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/trial_balance/acct-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_intercompany_links_open_accounting_in_all_valid_scopes() {
        let link = Entry::Link(Link::Intercompany(
            "ic-1".to_owned(),
            "overview".to_owned(),
        ));
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/intercompany/ic-1",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/intercompany/ic-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/@record/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/intercompany/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/departments/intercompany/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/bangkok/departments/intercompany/finance/accounting/records/intercompany/ic-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "intercompany",
                Some("/holdings/intercompany/finance/accounting/records/intercompany/ic-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting".to_owned())),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::Intercompany,
                Some(Link::Intercompany("ic-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/accounting/records/intercompany/ic-1/overview".to_owned())
                )
            ),
            Some((
                Screen::Intercompany,
                Some(Link::Intercompany("ic-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_intercompany(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_intercompany(path, slug)"));
        assert!(source.contains("Link::Intercompany(id.to_owned(), section)"));
        assert!(source.contains("IntercompanyRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_intercompany_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches//finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/departments//finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/history",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/Overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/overview ",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/overview/extra",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/overview/",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/",
            "/holdings/acme/finance/accounting/records/intercompany/",
            "/holdings/acme/finance/accounting/records/intercompany",
            "/holdings/acme/finance/accounting/records/intercompany/has space/overview",
            "/holdings/acme/finance/accounting/records/intercompany/ ic-1/overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1 /overview",
            "/holdings/acme/finance/accounting/records/intercompany//overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic%2F1/overview",
            "/holdings/acme/finance/accounting/records/intercompany/ic-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/intercompany/ic-1/overview",
            "/holdings/acme/branches/intercompany/finance/accounting/records/intercompany/ic-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/intercompany/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/intercompany/ic-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/intercompany/ic-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::Intercompany,
                Some(Link::Intercompany("ic-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_intercompany_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/intercompany/ic-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_consolidation_links_open_accounting_in_all_valid_scopes() {
        let elimination = Entry::Link(Link::ConsolidationElimination(
            "elim-1".to_owned(),
            "overview".to_owned(),
        ));
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/consolidation/run-1",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/consolidation/run-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/consolidation/run-1",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/consolidation/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/departments/consolidation/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/bangkok/departments/consolidation/finance/accounting/records/consolidation/run-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), accounting, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/accounting/records/consolidation_elimination/elim-1",
            "/holdings/acme/finance/accounting/records/consolidation_elimination/elim-1/overview",
            "/holdings/acme/@record/finance/accounting/records/consolidation_elimination/elim-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/consolidation_elimination/elim-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), elimination, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &elimination),
            Some((
                Screen::ConsolidationElimination,
                Some(Link::ConsolidationElimination("elim-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&elimination, &elimination), None);
        assert_eq!(
            entry_for(
                "consolidation",
                Some("/holdings/consolidation/finance/accounting/records/consolidation/run-1/overview".to_owned())
            ),
            accounting
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/records/consolidation_elimination/elim-1/history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/records/consolidation_elimination".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting".to_owned())),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_consolidation(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_consolidation(path, slug)"));
        assert!(source.contains("Link::ConsolidationElimination("));
        assert!(source.contains("ConsolidationEliminationRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_consolidation_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches//finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/departments//finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/history",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/Overview",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/overview ",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/overview/extra",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/overview/",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/",
            "/holdings/acme/finance/accounting/records/consolidation/",
            "/holdings/acme/finance/accounting/records/consolidation",
            "/holdings/acme/finance/accounting/records/consolidation/has space/overview",
            "/holdings/acme/finance/accounting/records/consolidation/ run-1/overview",
            "/holdings/acme/finance/accounting/records/consolidation/run-1 /overview",
            "/holdings/acme/finance/accounting/records/consolidation//overview",
            "/holdings/acme/finance/accounting/records/consolidation/run%2F1/overview",
            "/holdings/acme/finance/accounting/records/consolidation/run-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/finance/@record/accounting/records/consolidation_elimination/elim-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/consolidation/run-1/overview",
            "/holdings/acme/branches/consolidation/finance/accounting/records/consolidation/run-1/history",
            "/holdings/acme/@record/finance/accounting/records/consolidation/run-1/history",
            "/holdings/acme/@record/finance/accounting/records/consolidation/bad id/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/consolidation/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/consolidation/run-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/consolidation/run-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Journals, None))
        );
    }

    #[test]
    fn canonical_consolidation_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/consolidation/run-1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_finance_group_acquisition_links_open_accounting_in_all_valid_scopes() {
        let link = Entry::Link(Link::GroupAcquisition(
            "acq-1".to_owned(),
            "overview".to_owned(),
        ));
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_acquisition/acq-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/finance_group_acquisition/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/departments/finance_group_acquisition/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/bangkok/departments/finance_group_acquisition/finance/accounting/records/finance_group_acquisition/acq-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_group_acquisition",
                Some("/holdings/finance_group_acquisition/finance/accounting/records/finance_group_acquisition/acq-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting".to_owned())),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::GroupAcquisition,
                Some(Link::GroupAcquisition("acq-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1".to_owned())
                )
            ),
            Some((
                Screen::GroupAcquisition,
                Some(Link::GroupAcquisition("acq-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_group_acquisition(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_group_acquisition(path, slug)"));
        assert!(source.contains("Link::GroupAcquisition(id.to_owned(), section)"));
        assert!(source.contains("GroupAcquisitionRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_finance_group_acquisition_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/ acq-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition//overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_group_acquisition/acq-1/overview",
            "/holdings/acme/branches/finance_group_acquisition/finance/accounting/records/finance_group_acquisition/acq-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_group_acquisition/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_group_acquisition/acq-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_group_acquisition/acq-1".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::GroupAcquisition,
                Some(Link::GroupAcquisition("acq-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_finance_group_acquisition_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/finance_group_acquisition/acq-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_finance_report_snapshot_links_open_accounting_in_all_valid_scopes() {
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_report_snapshot/snap-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/finance_report_snapshot/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/departments/finance_report_snapshot/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/bangkok/departments/finance_report_snapshot/finance/accounting/records/finance_report_snapshot/snap-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), accounting, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_report_snapshot",
                Some("/holdings/finance_report_snapshot/finance/accounting/records/finance_report_snapshot/snap-1/overview".to_owned())
            ),
            accounting
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/reports".to_owned())),
            Entry::Section(Screen::Reports)
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview".to_owned())
                )
            ),
            Some((Screen::Journals, None))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_report_snapshot(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_report_snapshot(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Journals))"));
    }

    #[test]
    fn canonical_finance_report_snapshot_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/history",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/ snap-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot//overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/branches/finance_report_snapshot/finance/accounting/records/finance_report_snapshot/snap-1/history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_report_snapshot/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_report_snapshot/snap-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Journals, None))
        );
    }

    #[test]
    fn canonical_finance_report_snapshot_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_unknown/plan-1/overview",
            "/holdings/acme/finance/other/records/finance_report_snapshot/snap-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_finance_group_source_links_open_group_source_in_all_scopes() {
        let link = Entry::Link(Link::GroupSource(
            "src-1".to_owned(),
            "overview".to_owned(),
            None,
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_source/src-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_source/src-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((Screen::GroupSource, Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned(), None))))
        );
        assert_eq!(follow(&link, &link), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &link),
            Some((Screen::GroupSource, Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned(), None))))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_group_source(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_group_source(path, slug)"));
    }

    #[test]
    fn canonical_finance_group_source_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_source/src-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/",
            "/holdings/acme/finance/accounting/records/finance_group_source/",
            "/holdings/acme/finance/accounting/records/finance_group_source",
            "/holdings/acme/finance/accounting/records/finance_group_source/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/ src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_group_source//overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_group_source/src-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_group_source/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_group_source/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::GroupSource,
                Some(Link::GroupSource(
                    "src-1".to_owned(),
                    "overview".to_owned(),
                    None,
                ))
            ))
        );
    }

    #[test]
    fn canonical_finance_group_source_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/other/records/finance_group_source/src-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn legacy_finance_group_sources_links_open_group_source_in_all_scopes() {
        let link = Entry::Link(Link::GroupSource(
            "src-1".to_owned(),
            "overview".to_owned(),
            None,
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_sources/src-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_sources/src-1",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/finance_group_sources/finance/accounting/records/finance_group_sources/src-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_group_sources",
                Some(
                    "/holdings/finance_group_sources/finance/accounting/records/finance_group_sources/src-1/overview"
                        .to_owned()
                )
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((Screen::GroupSource, Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned(), None))))
        );
        assert_eq!(follow(&link, &link), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("\"finance_group_source\" | \"finance_group_sources\""));
        assert!(!source.contains("\"finance_group_sources\"\n                    | \"finance_group_edition\""));
    }

    #[test]
    fn legacy_finance_group_sources_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_sources/src-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/",
            "/holdings/acme/finance/accounting/records/finance_group_sources/",
            "/holdings/acme/finance/accounting/records/finance_group_sources",
            "/holdings/acme/finance/accounting/records/finance_group_sources/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/ src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources//overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_group_sources/src-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_group_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_group_sources/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::GroupSource,
                Some(Link::GroupSource(
                    "src-1".to_owned(),
                    "overview".to_owned(),
                    None,
                ))
            ))
        );
    }

    #[test]
    fn legacy_finance_group_sources_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/other/records/finance_group_sources/src-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn group_source_view_renders_actual_presenter_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn GroupSourceView").expect("group source view");
        let view = &source[view_at..];
        let end = view.find("#[cfg(test)]").expect("tests");
        assert!(view[..end]
            .contains("GroupSourceRecordSectionWithEdition(port.0, slug, id, edition, Some(section))"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::GroupSource =>").expect("group source screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::GroupSource =>"));
        assert!(mount.contains("GroupSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_source_section.clone(), edition: open_group_source_edition.clone() }"));
        assert!(mount.contains("{group_source_key}"));
        assert!(source.contains("Entry::Link(Link::GroupSource(id, section, edition))"));
        assert!(source.contains("GroupSourceRecordSectionWithEdition"));
    }

    #[test]
    fn canonical_finance_group_ownership_links_open_group_ownership_in_all_scopes() {
        let link = Entry::Link(Link::GroupOwnership(
            "own-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_ownership/own-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_ownership/own-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::GroupOwnership,
                Some(Link::GroupOwnership("own-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_group_ownership(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_group_ownership(path, slug)"));
    }

    #[test]
    fn canonical_finance_group_ownership_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_ownership/own-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/",
            "/holdings/acme/finance/accounting/records/finance_group_ownership",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/ own-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership//overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_group_ownership/own-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_group_ownership/own-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_group_ownership/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_group_ownership/own-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_group_ownership/own-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::GroupOwnership,
                Some(Link::GroupOwnership("own-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_finance_group_ownership_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/other/records/finance_group_ownership/own-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn group_ownership_view_renders_actual_presenter_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn GroupOwnershipView").expect("group ownership view");
        let view = &source[view_at..];
        let end = view.find("#[cfg(test)]").expect("tests");
        assert!(
            view[..end].contains("GroupOwnershipRecordSection(port.0, slug, id, Some(section))")
        );
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::GroupOwnership =>").expect("group ownership screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::GroupOwnership =>"));
        assert!(mount.contains("GroupOwnershipView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_ownership_section.clone() }"));
        assert!(mount.contains("{group_ownership_key}"));
        assert!(source.contains("Entry::Link(Link::GroupOwnership(id, section))"));
        assert!(source.contains("GroupSourceRecordSectionWithEdition"));
    }

    #[test]
    fn sales_links_open_sales_and_sales_settings_in_matching_workspace() {
        for raw in [
            "/holdings/acme/finance/documents/sales/sales",
            "/holdings/acme/finance/documents/sales/invoices",
            "/holdings/acme/finance/documents/sales/invoices?tab=invoices&q=acme&status=posted",
            "/holdings/acme/branches/bangkok/finance/documents/sales/invoices",
            "/finance/acme/documents/sales/invoices",
            "/holdings/acme/finance/sales",
            "/holdings/acme/finance/sales?tab=invoices",
            "/holdings/acme/finance/sales?tab=bogus",
            "/holdings/acme/branches/bangkok/finance/documents/sales/sales",
            "/holdings/acme/departments/ops/finance/sales",
            "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/sales",
            "/finance/acme/sales",
            "/finance/acme/documents/sales/sales",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(Screen::Sales),
                "{raw}"
            );
        }
        for (raw, tab) in [
            ("/holdings/acme/finance/documents/sales/receipts", "receipts"),
            (
                "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts",
                "receipts",
            ),
            ("/holdings/acme/departments/ops/finance/documents/sales/receipts", "receipts"),
            ("/holdings/acme/branches/bangkok/finance/documents/sales/receipts", "receipts"),
            ("/finance/acme/documents/sales/receipts", "receipts"),
            ("/holdings/acme/finance/documents/sales/quote", "quotations"),
            (
                "/holdings/acme/departments/ops/finance/documents/sales/quote?tab=quotations",
                "quotations",
            ),
            ("/finance/acme/documents/sales/quote", "quotations"),
            (
                "/holdings/acme/finance/documents/sales/sales?tab=orders&q=acme",
                "orders",
            ),
            ("/holdings/acme/finance/sales?tab=orders", "orders"),
            ("/holdings/acme/finance/sales?tab=receipts", "receipts"),
            ("/finance/acme/sales?tab=orders", "orders"),
            ("/holdings/acme/finance/sales/receipts", "receipts"),
            ("/finance/acme/sales/receipts", "receipts"),
            ("/finance/acme/documents/sales/sales?tab=orders", "orders"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::SalesTab(tab.to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/finance/documents/sales/settings",
            "/holdings/acme/finance/sales/settings",
            "/holdings/acme/branches/bangkok/finance/sales/settings",
            "/holdings/acme/departments/ops/finance/documents/sales/settings",
            "/finance/acme/sales/settings",
            "/finance/acme/documents/sales/settings",
            "/finance/acme/documents/sales/settings?tab=receipts",
            "/finance/acme/documents/sales/settings?tab=orders",
            "/finance/acme/documents/sales/settings?tab=bogus",
            "/holdings/acme/finance/documents/sales/settings?tab=receipts",
            "/finance/acme/sales/settings?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(Screen::SalesSettings),
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for("acme", Some("/holdings/acme/finance/sales".to_owned()))
            ),
            Some((Screen::Sales, None))
        );
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/sales/settings".to_owned())
                )
            ),
            Some((Screen::SalesSettings, None))
        );
        let receipts = entry_for(
            "acme",
            Some("/finance/acme/documents/sales/receipts".to_owned()),
        );
        assert_eq!(
            follow(&nav, &receipts),
            Some((
                Screen::Sales,
                Some(Link::SalesTab("receipts".to_owned()))
            ))
        );
        assert_eq!(
            follow(
                &entry_for("acme", Some("/holdings/acme/finance/sales".to_owned())),
                &receipts
            ),
            Some((
                Screen::Sales,
                Some(Link::SalesTab("receipts".to_owned()))
            ))
        );
    }

    #[test]
    fn sales_links_fail_closed_instead_of_home_on_bad_slug_scope_or_tail() {
        for raw in [
            "/holdings/other/finance/documents/sales/sales",
            "/holdings/other/finance/sales/settings",
            "/holdings/acme/branches//finance/sales",
            "/holdings/acme/finance/documents/sales",
            "/holdings/acme/finance/documents/sales/bogus",
            "/holdings/acme/finance/documents/sales/sales/extra",
            "/holdings/other/finance/documents/sales/invoices",
            "/holdings/other/finance/documents/sales/quote",
            "/holdings/other/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/invoices/extra",
            "/holdings/acme/finance/documents/sales/quote/extra",
            "/holdings/acme/finance/documents/sales/orders",
            "/holdings/acme/finance/documents/sales/new?kind=quote",
            "/holdings/acme/finance/documents/sales/new/extra",
            "/holdings/other/finance/documents/sales/new",
            "/finance/other/documents/sales/invoices",
            "/finance/acme/documents/sales/invoices/extra",
            "/finance/acme/documents/sales/quote/extra",
            "/finance/acme/documents/sales/orders",
            "/finance/acme/documents/sales/new?kind=quote",
            "/finance/acme/documents/sales/new/extra",
            "/holdings/acme/finance/documents/sales/settings/extra",
            "/holdings/acme/finance/sales/bogus",
            "/holdings/acme/finance/sales/",
            "/finance/other/sales",
            "/finance/other/sales/settings",
            "/finance/acme/sales/bogus",
            "/finance/acme/documents/sales",
            "/finance/acme/documents/sales/bogus",
            "/finance/acme/documents/sales/bogus?tab=receipts",
            "/finance/acme/documents/sales/new?tab=receipts",
            "/finance/acme/documents/sales/orders?tab=receipts",
            "/finance/acme/documents/sales/quotations",
            "/holdings/acme/finance/documents/sales/bogus?tab=receipts",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/sales".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//sales/settings".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/sales/documents/quote/q1/overview".to_owned())),
            Entry::Nav
        );
        let valid = entry_for("acme", Some("/holdings/acme/finance/sales".to_owned()));
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(follow(&Entry::Nav, &valid), Some((Screen::Sales, None)));
    }

    #[test]
    fn group_edition_source_links_open_group_source_with_validated_ids() {
        let link = Entry::Link(Link::GroupSource(
            "jrn-1".to_owned(),
            "overview".to_owned(),
            Some("ed-1".to_owned()),
        ));
        for raw in [
            "/holdings/acme/finance/reports/group-editions/ed-1/source/jrn-1",
            "/holdings/acme/finance/reports/group-editions/ed-1/source/jrn-1?tab=rows",
            "/holdings/acme/branches/bangkok/finance/reports/group-editions/ed-1/source/jrn-1",
            "/holdings/acme/departments/ops/finance/reports/group-editions/ed-1/source/jrn-1",
            "/holdings/acme/branches/bangkok/departments/ops/finance/reports/group-editions/ed-1/source/jrn-1",
            "/finance/acme/reports/group-editions/ed-1/source/jrn-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((Screen::GroupSource, Some(Link::GroupSource("jrn-1".to_owned(), "overview".to_owned(), Some("ed-1".to_owned())))))
        );
    }

    #[test]
    fn group_edition_source_links_fail_closed_instead_of_home_on_bad_ids_or_shape() {
        for raw in [
            "/holdings/other/finance/reports/group-editions/ed-1/source/jrn-1",
            "/holdings/acme/branches//finance/reports/group-editions/ed-1/source/jrn-1",
            "/holdings/acme/finance/reports/group-editions/ed-1/source",
            "/holdings/acme/finance/reports/group-editions/ed-1/jrn-1",
            "/holdings/acme/finance/reports/group-editions/ed-1/show/jrn-1",
            "/holdings/acme/finance/reports/group-editions/ed-1/source/jrn-1/overview",
            "/holdings/acme/finance/reports/group-editions/ed-1/source/",
            "/holdings/acme/finance/reports/group-editions/has space/source/jrn-1",
            "/holdings/acme/finance/reports/group-editions/ed-1/source/has space",
            "/holdings/acme/finance/reports/group-editions//source/jrn-1",
            "/finance/other/reports/group-editions/ed-1/source/jrn-1",
            "/finance/acme/reports/group-editions/ed-1/source",
            "/finance/acme/reports/group-editions/ed-1/source/jrn-1/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/reports/group-editions/ed-1/source/{}",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/reports/group-editions/{}/source/jrn-1",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//finance/reports/group-editions/ed-1/source/jrn-1".to_owned())
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/reports/group-editions/ed-1/source/jrn-1".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
    }

    #[test]
    fn sales_views_render_actual_owner_presenters_through_typed_port() {
        let source = include_str!("finance.rs");
        let sales_at = source.find("fn SalesView").expect("sales view");
        let sales_view = &source[sales_at..];
        let sales_end = sales_view.find("fn SalesSettingsView").expect("sales settings view");
        assert!(sales_view[..sales_end].contains("SalesWithTab(port.0, slug, tab, on_tab, on_receipt)"));
        let settings_at = source.find("fn SalesSettingsView").expect("sales settings view");
        let settings_view = &source[settings_at..];
        let settings_end = settings_view.find("#[cfg(test)]").expect("tests");
        assert!(
            settings_view[..settings_end].contains("SalesSettings(port.0, slug)")
        );
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Sales =>"));
        assert!(mount.contains("Screen::SalesSettings =>"));
        assert!(mount.contains("SalesView { port: view.clone(), slug: slug.clone(), tab: open_sales_tab.clone(), on_tab: sales_tab_cb, on_receipt: Some(sales_receipt_cb) }"));
        assert!(mount.contains("{Screen::Sales.key()}-{stamp}"));
        assert!(!mount.contains("{Screen::Sales.key()}-{stamp}-{open_sales_tab}"));
        assert!(mount.contains("SalesSettingsView { port: view.clone(), slug: slug.clone() }"));
        assert!(source.contains("entry_for_sales(path, slug, query)"));
        assert!(source.contains("entry_for_group_edition_source(path, slug)"));
    }

    #[test]
    fn sales_tab_retention_wires_callback_entry_route_sync_and_section_reset() {
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/receipts", "acme", ""),
            Some(Entry::Link(Link::SalesTab("receipts".to_owned())))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/orders", "acme", ""),
            Some(Entry::Link(Link::SalesTab("orders".to_owned())))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/quote", "acme", ""),
            Some(Entry::Link(Link::SalesTab("quotations".to_owned())))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/invoices", "acme", ""),
            Some(Entry::Section(Screen::Sales))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/settings", "acme", ""),
            Some(Entry::Section(Screen::SalesSettings))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/receipts/rcpt-1", "acme", ""),
            Some(Entry::Link(Link::SalesReceipt("rcpt-1".to_owned())))
        );
        assert_eq!(
            super::entry_for_sales(
                "/holdings/acme/branches/bangkok/departments/ops/finance/sales/receipts/rcpt-1",
                "acme",
                ""
            ),
            Some(Entry::Link(Link::SalesReceipt("rcpt-1".to_owned())))
        );
        assert_eq!(
            super::entry_for_sales("/holdings/acme/finance/sales/receipts/has space", "acme", ""),
            Some(Entry::Unavailable)
        );
        assert_eq!(
            super::entry_for_sales("/holdings/other/finance/sales/receipts/rcpt-1", "acme", ""),
            Some(Entry::Unavailable)
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount = &mount[..mount.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("sales_tab_cb = Callback::new(move |tab: String|"));
        assert!(mount.contains("sales_tab.set(Some(tab.clone()))"));
        assert!(mount.contains("sales_tab_for_tail(&tab).is_none()"));
        assert!(mount.contains("sync_sales_tab_route(&current, &sales_slug, &tab)"));
        assert!(mount.contains("if target == Screen::Sales"));
        assert!(mount.contains("sales_tab.set(None)"));
    }

    #[test]
    fn sales_tab_route_builds_canonical_supported_same_origin_paths() {
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/sales", "acme", "receipts"),
            Some("/holdings/acme/finance/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_tab_route(
                "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/sales?tab=orders",
                "acme",
                "quotations"
            ),
            Some("/holdings/acme/branches/bangkok/departments/ops/finance/sales/quote".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/sales/receipts", "acme", "invoices"),
            Some("/holdings/acme/finance/sales/invoices".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?tab=receipts", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/documents/sales/sales?tab=orders", "acme", "orders"),
            Some("/finance/acme/documents/sales/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/documents/sales/receipts", "acme", "quotations"),
            Some("/finance/acme/documents/sales/quote".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/holdings/other/finance/sales", "acme", "receipts"),
            None
        );
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/sales", "acme", "bogus"),
            None
        );
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/sales/settings", "acme", "receipts"),
            None
        );
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/documents/sales/receipts/rcpt-1", "acme", "orders"),
            None
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/holdings/acme/finance/sales", "acme", "orders")),
            Entry::Link(Link::SalesTab("orders".to_owned()))
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/finance/acme/sales", "acme", "receipts")),
            Entry::Link(Link::SalesTab("receipts".to_owned()))
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/finance/acme/documents/sales/sales", "acme", "orders")),
            Entry::Link(Link::SalesTab("orders".to_owned()))
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/holdings/acme/finance/sales/receipts", "acme", "invoices")),
            Entry::Section(Screen::Sales)
        );
        assert_eq!(
            super::sales_tab_route("/dom/holdings/acme/finance/sales", "acme", "receipts"),
            Some("/dom/holdings/acme/finance/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/blitz/holdings/acme/finance/sales/receipts", "acme", "invoices"),
            Some("/blitz/holdings/acme/finance/sales/invoices".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/dom/finance/acme/sales?tab=receipts", "acme", "orders"),
            Some("/dom/finance/acme/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/blitz/finance/acme/documents/sales/receipts", "acme", "quotations"),
            Some("/blitz/finance/acme/documents/sales/quote".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/dom/finance/acme/sales?product=finance", "acme", "orders"),
            Some("/dom/finance/acme/sales?tab=orders&product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?tab=receipts&product=finance", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders&product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/documents/sales/sales?product=finance", "acme", "orders"),
            Some("/finance/acme/documents/sales/sales?tab=orders&product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/blitz/finance/acme/documents/sales/receipts?product=finance", "acme", "quotations"),
            Some("/blitz/finance/acme/documents/sales/quote?product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/holdings/acme/finance/sales?product=finance", "acme", "receipts"),
            Some("/holdings/acme/finance/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?product=bogus", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?product=finance&product=sales", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?product&product=finance", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?prod%75ct=finance", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders&product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales?product=%66inance", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders&product=finance".to_owned())
        );
        assert_eq!(
            super::sales_tab_route("/finance/acme/sales#product=finance", "acme", "orders"),
            Some("/finance/acme/sales?tab=orders".to_owned())
        );
        for raw in [
            "/dom/dom/holdings/acme/finance/sales",
            "/dom/blitz/holdings/acme/finance/sales",
            "/blitz/dom/finance/acme/sales",
            "/blitz/blitz/finance/acme/sales",
            "/dombook/holdings/acme/finance/sales",
            "/dom/holdings/other/finance/sales",
            "/dom/holdings/acme/finance/sales/settings",
            "/dom/finance/acme/documents/sales/receipts/rcpt-1",
        ] {
            assert_eq!(super::sales_tab_route(raw, "acme", "orders"), None, "{raw}");
        }
        assert_eq!(
            super::sales_tab_route("/dom/holdings/acme/finance/sales", "acme", "bogus"),
            None
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/dom/holdings/acme/finance/sales", "acme", "orders")),
            Entry::Link(Link::SalesTab("orders".to_owned()))
        );
        assert_eq!(
            super::entry_for("acme", super::sales_tab_route("/blitz/finance/acme/sales?product=finance", "acme", "receipts")),
            Entry::Link(Link::SalesTab("receipts".to_owned()))
        );
    }

    #[test]
    fn canonical_cash_forecast_sources_links_open_cash_forecast_in_all_scopes() {
        let link = Entry::Link(Link::CashForecast("2026-10".to_owned(), None, None));
        for raw in [
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/departments/sales/finance/cash/records/cash_forecast_sources/2026-10",
            "/holdings/acme/branches/bangkok/departments/sales/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/@record/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/bangkok/@record/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/cash_forecast_sources/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/departments/cash_forecast_sources/finance/cash/records/cash_forecast_sources/2026-10",
            "/holdings/acme/branches/cash_forecast_sources/departments/cash_forecast_sources/@record/finance/cash/records/cash_forecast_sources/2026-10/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "cash_forecast_sources",
                Some("/holdings/cash_forecast_sources/finance/cash/records/cash_forecast_sources/2026-10/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((Screen::CashForecast, Some(Link::CashForecast("2026-10".to_owned(), None, None))))
        );
        assert_eq!(follow(&link, &link), None);
        let arg_link = Entry::Link(Link::CashForecast(
            "2026-10".to_owned(),
            Some("chart-2".to_owned()),
            Some("2026-10-01".to_owned()),
        ));
        for raw in [
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=chart-2&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?asOf=2026-10-01&chartId=chart-2",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10?chartId=chart%2D2&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chart%49d=chart-2&%61sOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?%74ab=rows&chartId=chart-2&asOf=2026-10-01",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), arg_link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/cash/records/cash_forecast_sources/2024-02/overview?chartId=chart-2&asOf=2024-02-29".to_owned())
            ),
            Entry::Link(Link::CashForecast(
                "2024-02".to_owned(),
                Some("chart-2".to_owned()),
                Some("2024-02-29".to_owned())
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &arg_link),
            Some((Screen::CashForecast, Some(Link::CashForecast("2026-10".to_owned(), Some("chart-2".to_owned()), Some("2026-10-01".to_owned())))))
        );
        assert_eq!(
            follow(&link, &arg_link),
            Some((Screen::CashForecast, Some(Link::CashForecast("2026-10".to_owned(), Some("chart-2".to_owned()), Some("2026-10-01".to_owned())))))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_cash_forecast_sources(path: &str, slug: &str, query: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_cash_forecast_sources(path, slug, query)"));
        assert!(source.contains("CashForecastRecord(port.0, slug, id)"));
        assert!(source.contains("Entry::Link(Link::CashForecast(id, chart_id, as_of))"));
        assert!(source.contains("chart_id: Option<String>"));
        assert!(source.contains("get_cash_forecast(chart, Some(as_of))"));
        assert!(source.contains("(Some(chart), Some(as_of))"));
        assert!(source.contains("forecast.months.iter().find(|month| month.month == id)"));
        assert!(source.contains("(Some(_), Some(_)) => match &*forecast_got"));
        assert!(source.contains("cash_forecast_lookup(cash_forecast_text, cash_forecast_id, cash_forecast_chart, cash_forecast_as_of)"));
        assert!(source.contains("if let Some(mut cleared) = clear_chart"));
        assert!(source.contains("if let Some(mut cleared) = clear_as_of"));
    }

    #[test]
    fn canonical_cash_forecast_sources_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/other/branches/bangkok/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/other/branches/cash_forecast_sources/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/cash_forecast_sources/departments//finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches//finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/../finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/main%2Fevil/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/departments//finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/bangkok/departments//finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/history",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/Overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview ",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview/extra",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview/",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/",
            "/holdings/acme/finance/cash/records/cash_forecast_sources",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/has space/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/ 2026-10/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10 /overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources//overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026%2F10/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/over%76iew",
            "/holdings/acme/finance/@record/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/@record/@record/finance/cash/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=chart-2",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&chartId=b&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026-10-01&asOf=2026-10-02",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026-13-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026-02-30",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026-02-29",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026/10/01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=2026-1-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=%ZZ&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&asOf=%2",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a%01b&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chart%49d=a&chartId=b&asOf=2026-10-01",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId=a&%61sOf=2026-10-01&asOf=2026-10-02",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chart%49d=a",
            "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chart%49d&asOf=2026-10-01",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/cash/records/cash_forecast_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview?chartId={}&asOf=2026-10-01",
                    "c".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/cash/records/cash_forecast_sources/2026-10/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/cash/records/cash_forecast_sources/2026-10/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::CashForecast, Some(Link::CashForecast("2026-10".to_owned(), None, None))))
        );
    }

    #[test]
    fn canonical_cash_forecast_sources_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/cash/records/invoice/inv-1/overview",
            "/holdings/acme/finance/cash/other/collection_case/case-1/overview",
            "/holdings/acme/finance/other/records/cash_forecast_sources/2026-10/overview",
            "/holdings/acme/finance/accounting/records/cash_forecast_sources/2026-10/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_accrual_record_links_open_typed_accrual_in_matching_workspace() {
        let schedule = Entry::Link(Link::AccrualSchedule(
            "sched-1".to_owned(),
            "overview".to_owned(),
        ));
        let run = Entry::Link(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/overview?tab=runs",
            "/holdings/acme/@record/finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/accrual_schedule/sched-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/branches/accrual_schedule/finance/accounting/records/accrual_schedule/sched-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), schedule, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/accounting/records/accrual_run/run-1",
            "/holdings/acme/finance/accounting/records/accrual_run/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/accrual_run/run-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/accrual_run/run-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), run, "{raw}");
        }
        assert_eq!(
            entry_for(
                "accrual_schedule",
                Some("/holdings/accrual_schedule/finance/accounting/records/accrual_schedule/sched-1/overview".to_owned())
            ),
            schedule
        );
        assert_eq!(
            follow(&Entry::Nav, &schedule),
            Some((
                Screen::AccrualSchedule,
                Some(Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &run),
            Some((
                Screen::AccrualRun,
                Some(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&schedule, &schedule), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_accrual_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_accrual_record(path, slug)"));
    }

    #[test]
    fn canonical_accrual_record_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/other/@record/finance/accounting/records/accrual_run/run-1/overview",
            "/holdings/acme/branches//finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/accrual_run/run-1/overview",
            "/holdings/acme/departments//finance/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/accrual_run/run-1/overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/history",
            "/holdings/acme/finance/accounting/records/accrual_run/run-1/Overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/overview ",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/overview/extra",
            "/holdings/acme/finance/accounting/records/accrual_run/run-1/overview/",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/",
            "/holdings/acme/finance/accounting/records/accrual_schedule/",
            "/holdings/acme/finance/accounting/records/accrual_run",
            "/holdings/acme/finance/accounting/records/accrual_schedule/has space/overview",
            "/holdings/acme/finance/accounting/records/accrual_run/ run-1/overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1 /overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule//overview",
            "/holdings/acme/finance/accounting/records/accrual_run/run%2F1/overview",
            "/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/accrual_run/run-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/accrual_schedule/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/accrual_run/run-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/accrual_schedule/sched-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::AccrualSchedule,
                Some(Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_tax_record_links_open_typed_tax_records_in_matching_workspace() {
        let entry = Entry::Link(Link::TaxEntry("tax-1".to_owned(), "overview".to_owned()));
        let correction =
            Entry::Link(Link::TaxCorrection("corr-1".to_owned(), "overview".to_owned()));
        let package = Entry::Link(Link::TaxPackage("pkg-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/tax/entries/tax-1",
            "/holdings/acme/finance/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/finance/accounting/tax/entries/tax-1/overview?tab=evidence",
            "/holdings/acme/@record/finance/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/tax/entries/tax-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/branches/entries/finance/accounting/tax/entries/tax-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), entry, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/accounting/tax/corrections/corr-1",
            "/holdings/acme/finance/accounting/tax/corrections/corr-1/overview",
            "/holdings/acme/@record/finance/accounting/tax/corrections/corr-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/tax/corrections/corr-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), correction, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/accounting/tax/packages/pkg-1",
            "/holdings/acme/finance/accounting/tax/packages/pkg-1/overview",
            "/holdings/acme/@record/finance/accounting/tax/packages/pkg-1/overview",
            "/holdings/acme/departments/sales/@record/finance/accounting/tax/packages/pkg-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), package, "{raw}");
        }
        assert_eq!(
            entry_for(
                "entries",
                Some("/holdings/entries/finance/accounting/tax/entries/tax-1/overview".to_owned())
            ),
            entry
        );
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((
                Screen::TaxEntry,
                Some(Link::TaxEntry("tax-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&entry, &correction),
            Some((
                Screen::TaxCorrection,
                Some(Link::TaxCorrection("corr-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&correction, &package),
            Some((
                Screen::TaxPackage,
                Some(Link::TaxPackage("pkg-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&package, &package), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_tax_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_tax_record(path, slug)"));
    }

    #[test]
    fn canonical_tax_record_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/tax/entries/tax-1/overview",
            "/holdings/other/@record/finance/accounting/tax/packages/pkg-1/overview",
            "/holdings/acme/branches//finance/accounting/tax/corrections/corr-1/overview",
            "/holdings/acme/branches/../finance/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/departments//finance/accounting/tax/packages/pkg-1/overview",
            "/holdings/acme/finance/accounting/tax/entries/tax-1/history",
            "/holdings/acme/finance/accounting/tax/corrections/corr-1/Overview",
            "/holdings/acme/finance/accounting/tax/packages/pkg-1/overview ",
            "/holdings/acme/finance/accounting/tax/entries/tax-1/overview/extra",
            "/holdings/acme/finance/accounting/tax/corrections/corr-1/overview/",
            "/holdings/acme/finance/accounting/tax/packages/pkg-1/",
            "/holdings/acme/finance/accounting/tax/entries/",
            "/holdings/acme/finance/accounting/tax/entries/has space/overview",
            "/holdings/acme/finance/accounting/tax/corrections/ corr-1/overview",
            "/holdings/acme/finance/accounting/tax/packages/pkg-1 /overview",
            "/holdings/acme/finance/accounting/tax/entries//overview",
            "/holdings/acme/finance/accounting/tax/corrections/corr%2F1/overview",
            "/holdings/acme/finance/accounting/tax/packages/pkg-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/tax/entries/tax-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/tax/packages/pkg-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/tax/entries/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/tax/corrections/corr-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/tax/packages/pkg-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::TaxPackage,
                Some(Link::TaxPackage("pkg-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_tax_packages_index_opens_tax_packages_in_matching_workspace() {
        let section = Entry::Section(Screen::TaxPackages);
        for raw in [
            "/holdings/acme/finance/accounting/tax/packages",
            "/holdings/acme/finance/accounting/tax/packages?tab=overview",
            "/holdings/acme/@record/finance/accounting/tax/packages",
            "/holdings/acme/branches/bangkok/finance/accounting/tax/packages",
            "/holdings/acme/departments/sales/finance/accounting/tax/packages",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/tax/packages",
            "/finance/acme/tax",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
        }
        for raw in [
            "/holdings/other/finance/accounting/tax/packages",
            "/holdings/acme/finance/accounting/tax/packages/",
            "/holdings/acme/finance/accounting/tax/entries",
            "/holdings/acme/finance/accounting/tax/corrections",
            "/finance/other/tax",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(follow(&Entry::Nav, &section), Some((Screen::TaxPackages, None)));
        let source = include_str!("finance.rs");
        assert!(source.contains("fn TaxPackagesView"));
        assert!(source.contains("TaxPackages(port.0, slug)"));
        assert!(source.contains("Screen::TaxPackages =>"));
    }

    #[test]
    fn canonical_short_tax_package_links_open_typed_package_in_matching_workspace() {
        let package = Entry::Link(Link::TaxPackage("pkg-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/finance/acme/tax/packages/pkg-1",
            "/finance/acme/tax/packages/pkg-1?tab=overview",
            "/finance/acme/accounting/tax/packages/pkg-1",
            "/finance/acme/accounting/tax/packages/pkg-1/overview",
            "/finance/acme/accounting/tax/packages/pkg-1/overview?tab=events",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), package, "{raw}");
        }
        assert_eq!(
            entry_for("tax", Some("/finance/tax/tax/packages/pkg-1".to_owned())),
            package
        );
        assert_eq!(
            entry_for(
                "packages",
                Some("/finance/packages/accounting/tax/packages/pkg-1/overview".to_owned())
            ),
            package
        );
        assert_eq!(
            follow(&Entry::Nav, &package),
            Some((
                Screen::TaxPackage,
                Some(Link::TaxPackage("pkg-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&package, &package), None);
        for raw in [
            "/finance/other/tax/packages/pkg-1",
            "/finance/other/accounting/tax/packages/pkg-1/overview",
            "/finance/acme/tax/packages/pkg-1/overview",
            "/finance/acme/tax/packages",
            "/finance/acme/accounting/tax/packages",
            "/finance/acme/accounting/tax/packages/pkg-1/history",
            "/finance/acme/accounting/tax/packages/pkg-1/Overview",
            "/finance/acme/accounting/tax/packages/pkg-1/overview ",
            "/finance/acme/accounting/tax/packages/pkg-1/overview/extra",
            "/finance/acme/accounting/tax/packages/pkg-1/",
            "/finance/acme/accounting/tax/packages/",
            "/finance/acme/tax/packages/has space",
            "/finance/acme/accounting/tax/packages/ pkg-1/overview",
            "/finance/acme/accounting/tax/packages/pkg-1 /overview",
            "/finance/acme/accounting/tax/packages//overview",
            "/finance/acme/tax/packages/pkg%2F1",
            "/finance/acme/accounting/tax/packages/pkg-1/over%76iew",
            "/finance/acme/@record/tax/packages/pkg-1",
            "/finance/acme/accounting/@record/tax/packages/pkg-1/overview",
            "/finance/acme/tax/entries/tax-1",
            "/finance/acme/accounting/tax/entries/tax-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/finance/acme/accounting/tax/packages/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//tax/packages/pkg-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("return Entry::Link(Link::TaxPackage(id.to_owned(), section));"));
        assert!(source.contains(
            "return Entry::Link(Link::TaxPackage(id.to_owned(), \"overview\".to_owned()));"
        ));
    }

    #[test]
    fn canonical_sales_receipt_links_open_receipt_in_matching_workspace() {
        let link = Entry::Link(Link::SalesReceipt("rcpt-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/departments/sales/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1?tab=receipts",
            "/finance/acme/documents/sales/receipts/rcpt-1",
            "/finance/acme/documents/sales/receipts/rcpt-1?tab=receipts",
            "/holdings/acme/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-1",
            "/holdings/acme/departments/sales/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/sales/receipts/rcpt-1",
            "/finance/acme/sales/receipts/rcpt-1",
            "/dom/holdings/acme/finance/sales/receipts/rcpt-1",
            "/blitz/finance/acme/sales/receipts/rcpt-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        for raw in [
            "/holdings/other/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/finance/documents/sales/receipts/",
            "/holdings/acme/finance/documents/sales/receipts/has space",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1/extra",
            "/finance/other/documents/sales/receipts/rcpt-1",
            "/finance/acme/documents/sales/receipts/",
            "/finance/acme/documents/sales/receipts/has space",
            "/finance/acme/documents/sales/receipts/rcpt-1/extra",
            "/holdings/other/finance/sales/receipts/rcpt-1",
            "/holdings/acme/finance/sales/receipts/",
            "/holdings/acme/finance/sales/receipts/has space",
            "/holdings/acme/finance/sales/receipts/rcpt-1/extra",
            "/holdings/acme/@record/finance/sales/receipts/rcpt-1",
            "/finance/other/sales/receipts/rcpt-1",
            "/finance/acme/sales/receipts/",
            "/finance/acme/sales/receipts/has space",
            "/finance/acme/sales/receipts/rcpt-1/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((Screen::SalesReceipt, Some(Link::SalesReceipt("rcpt-1".to_owned()))))
        );
        assert_eq!(
            super::sales_receipt_route("", "acme", "rcpt-1"),
            Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1".to_owned())
        );
        assert_eq!(super::sales_receipt_route("", "acme", "has space"), None);
        assert_eq!(super::sales_receipt_route("", "acme", ""), None);
        assert_eq!(super::sales_receipt_route("", "has space", "rcpt-1"), None);
        assert_eq!(super::sales_receipt_route("", "", "rcpt-1"), None);
        for (current, expected) in [
            (
                "/dom/finance/acme/documents/sales/receipts?tab=receipts&access_token=synthetic#detail",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/blitz/holdings/acme/branches/bangkok/finance/documents/sales/receipts?access_token=synthetic",
                "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/dom/holdings/acme/finance/sales/receipts",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/finance/acme/documents/sales/receipts?tab=receipts&access_token=synthetic",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/holdings/acme/finance/documents/sales/receipts?access_token=synthetic",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-9",
                "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/finance/acme/sales/receipts?tab=receipts",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            (
                "/dom/holdings/acme/departments/ops/finance/sales/receipts/rcpt-9?access_token=synthetic",
                "/holdings/acme/departments/ops/finance/documents/sales/receipts/rcpt-1",
            ),
        ] {
            let route = super::sales_receipt_route(current, "acme", "rcpt-1");
            assert_eq!(route.as_deref(), Some(expected), "{current}");
            let route_text = route.as_deref().unwrap_or_default();
            assert!(!route_text.starts_with("/dom/"), "{current}");
            assert!(!route_text.starts_with("/blitz/"), "{current}");
            assert!(!route_text.contains("synthetic"), "{current}");
            assert_eq!(
                super::entry_for("acme", route.clone()),
                Entry::Link(Link::SalesReceipt("rcpt-1".to_owned())),
                "{current}"
            );
            assert_eq!(
                super::entry_for("other", route.clone()),
                Entry::Unavailable,
                "{current}"
            );
            assert!(super::is_sales_receipt_entry(expected, "acme"), "{current}");
            assert!(!super::is_sales_receipt_entry(expected, "other"), "{current}");
        }
        for current in [
            "/dom/dom/finance/acme/documents/sales/receipts",
            "/dom/blitz/holdings/acme/finance/sales/receipts",
            "/blitz/blitz/finance/acme/documents/sales/receipts",
            "/dombook/holdings/acme/finance/sales/receipts",
            "/dom",
            "/dom/holdings/other/finance/sales/receipts",
            "/dom/holdings/acme/finance/sales/settings",
            "/dom/holdings/acme/finance",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1/extra",
            "/finance/acme/sales/receipts/rcpt-1/extra",
            "/holdings/acme/finance/sales/receipts/rcpt-1/extra",
        ] {
            assert_eq!(super::sales_receipt_route(current, "acme", "rcpt-1"), None, "{current}");
        }
        let source = include_str!("finance.rs");
        assert!(source.contains("fn SalesReceiptView"));
        assert!(source.contains("SalesReceiptRecord(port.0, slug, id)"));
        assert!(source.contains("Screen::SalesReceipt =>"));
        assert!(source.contains("sales_receipt_cb = Callback::new(move |id: String|"));
        assert!(source.contains("let Some(id) = clean_id(&id)"));
        assert!(source.contains("let current = raw_route(&sales_receipt_slug).unwrap_or_default();"));
        assert!(source.contains("sales_receipt_route(&current, &sales_receipt_slug, &id)"));
        assert!(source.contains("sales_receipt_id.set(Some(id))"));
        assert!(source.contains("screen.set(Screen::SalesReceipt)"));
        assert!(source.contains("push_route(&route)"));
        assert!(source.contains("on_receipt: Some(sales_receipt_cb)"));
    }

    #[test]
    fn receipt_entry_uses_typed_parser_and_canonical_href() {
        for raw in [
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1?tab=orders",
            "/holdings/acme/finance/documents/sales/receipts?tab=orders",
            "/finance/acme/sales/receipts/rcpt-1?recordSection=bogus",
            "/holdings/acme/finance/documents/sales/receipts/..",
            "/holdings/acme/finance/documents/sales/receipts/.",
            "/holdings/ACME/finance/documents/sales/receipts/rcpt-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert!(!super::is_sales_receipt_entry(raw, "acme"), "{raw}");
        }
        assert_eq!(super::sales_receipt_route("", "acme", ".."), None);
        assert_eq!(
            super::sales_receipt_route(
                "/finance/acme/sales?tab=receipts",
                "acme",
                "rcpt-1"
            ),
            Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1".to_owned())
        );
        assert_eq!(
            super::sales_receipt_route(
                "/holdings/acme/branches/bangkok/finance/sales?tab=receipts",
                "acme",
                "rcpt-1"
            ),
            Some(
                "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1"
                    .to_owned()
            )
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("ReceiptRoute::parse(raw, slug, ReceiptRoutePolicy::LEGACY)"));
        assert!(source.contains("ReceiptRoute::detail("));
        assert!(source.contains("ReceiptRoute::list("));
        assert!(source.contains("route.href()"));
    }

    #[test]
    fn sales_receipt_entry_accepts_only_receipts_list_and_detail_for_exact_holding() {
        for path in [
            "/holdings/acme/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts",
            "/holdings/acme/departments/sales/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/sales/receipts",
            "/holdings/acme/finance/sales/receipts",
            "/finance/acme/documents/sales/receipts",
            "/finance/acme/documents/sales/receipts?tab=receipts",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/departments/sales/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/sales/receipts/rcpt-1",
            "/finance/acme/documents/sales/receipts/rcpt-1",
            "/finance/acme/documents/sales/receipts/rcpt-1?tab=receipts#detail",
            "/dom/holdings/acme/finance/documents/sales/receipts",
            "/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/dom/finance/acme/documents/sales/receipts/rcpt-1",
            "/blitz/holdings/acme/finance/documents/sales/receipts",
            "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/blitz/finance/acme/documents/sales/receipts",
            "/holdings/acme/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-1",
            "/holdings/acme/departments/ops/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/ops/finance/sales/receipts/rcpt-1",
            "/finance/acme/sales/receipts",
            "/finance/acme/sales/receipts/rcpt-1",
            "/dom/holdings/acme/finance/sales/receipts/rcpt-1",
            "/blitz/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-1",
            "/dom/finance/acme/sales/receipts/rcpt-1",
        ] {
            assert!(super::is_sales_receipt_entry(path, "acme"), "{path}");
        }
        for holding in ["", "has space", " acme", "acme ", ".", "..", "ac/me"] {
            assert!(
                !super::is_sales_receipt_entry(
                    "/finance/acme/documents/sales/receipts/rcpt-1",
                    holding
                ),
                "{holding:?}"
            );
        }
        for path in [
            "",
            "/holdings/other/finance/documents/sales/receipts/rcpt-1",
            "/finance/other/documents/sales/receipts/rcpt-1",
            "/holdings/acme/finance/documents/sales/receipts/",
            "/holdings/acme/finance/documents/sales/receipts/has space",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1/extra",
            "/finance/acme/documents/sales/receipts/",
            "/finance/acme/documents/sales/receipts/rcpt-1/extra",
            "/holdings/acme/finance/documents/sales/invoices",
            "/holdings/acme/finance/documents/sales/quote",
            "/holdings/acme/finance/documents/sales/settings",
            "/holdings/acme/finance/documents/sales/new",
            "/holdings/acme/finance/sales",
            "/holdings/acme/finance/sales/settings",
            "/finance/acme/documents/sales/invoices",
            "/finance/acme/documents/sales/settings",
            "/finance/acme/sales",
            "/holdings/acme/branches/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/unknown/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/extra/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/@record/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/@record/finance/documents/sales/receipts",
            "/dom/dom/finance/acme/documents/sales/receipts/rcpt-1",
            "/blitz/blitz/finance/acme/documents/sales/receipts/rcpt-1",
            "/domx/finance/acme/documents/sales/receipts/rcpt-1",
            "finance/acme/documents/sales/receipts/rcpt-1",
            "/holdings/other/finance/sales/receipts/rcpt-1",
            "/finance/other/sales/receipts/rcpt-1",
            "/holdings/acme/finance/sales/receipts/",
            "/holdings/acme/finance/sales/receipts/rcpt-1/extra",
            "/finance/acme/sales/receipts/",
            "/finance/acme/sales/receipts/rcpt-1/extra",
            "/holdings/acme/@record/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/finance/sales/receipts/rcpt-1",
            "/dom/dom/finance/acme/sales/receipts/rcpt-1",
        ] {
            assert!(!super::is_sales_receipt_entry(path, "acme"), "{path}");
        }
        assert_eq!(
            super::sales_receipt_route("", "acme", "rcpt-1"),
            Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1".to_owned())
        );
        assert_eq!(
            super::sales_receipt_route(
                "/dom/finance/acme/documents/sales/receipts?access_token=synthetic",
                "acme",
                "rcpt-1"
            ),
            Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1".to_owned())
        );
        assert_eq!(
            super::sales_receipt_route(
                "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-9",
                "acme",
                "rcpt-1"
            ),
            Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1".to_owned())
        );
        assert!(super::is_sales_receipt_entry(
            "/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "acme"
        ));
        assert!(super::is_sales_receipt_entry(
            "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "acme"
        ));
    }

    #[test]
    fn native_receipt_and_statement_transitions_keep_scoped_rust_state_routes() {
        assert_eq!(
            super::sales_receipts_route(
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
                "acme"
            ),
            Some("/holdings/acme/finance/documents/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_receipts_route(
                "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1?access_token=synthetic",
                "acme"
            ),
            Some("/holdings/acme/finance/documents/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_receipts_route(
                "/dom/holdings/acme/branches/bangkok/departments/ops/finance/sales/receipts/rcpt-9?access_token=synthetic#detail",
                "acme"
            ),
            Some("/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts".to_owned())
        );
        for current in [
            "/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1?access_token=synthetic",
            "/dom/finance/acme/documents/sales/receipts?tab=receipts&access_token=synthetic",
        ] {
            let route = super::sales_receipts_route(current, "acme").expect("canonical receipts route");
            assert!(!route.starts_with("/dom/"), "{current}");
            assert!(!route.starts_with("/blitz/"), "{current}");
            assert!(!route.contains("synthetic"), "{current}");
            assert_eq!(
                super::entry_for("acme", Some(route.clone())),
                Entry::Link(Link::SalesTab("receipts".to_owned())),
                "{current}"
            );
            assert_eq!(
                super::entry_for("other", Some(route.clone())),
                Entry::Unavailable,
                "{current}"
            );
            assert!(super::is_sales_receipt_entry(&route, "acme"), "{current}");
            assert!(!super::is_sales_receipt_entry(&route, "other"), "{current}");
        }
        assert_eq!(
            super::sales_receipts_route("", "acme"),
            Some("/holdings/acme/finance/documents/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_receipts_route(
                "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1",
                "acme"
            ),
            Some("/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts".to_owned())
        );
        assert_eq!(
            super::sales_receipt_route(
                "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1",
                "acme",
                "rcpt-2"
            ),
            Some("/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-2".to_owned())
        );
        for current in [
            "/holdings/other/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/finance/sales/settings",
            "/dom/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/dom/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1",
        ] {
            assert_eq!(super::sales_receipts_route(current, "acme"), None, "{current}");
        }
        assert_eq!(super::sales_receipts_route("", "has space"), None);
        assert_eq!(super::sales_receipts_route("", ""), None);
        assert_eq!(
            super::statement_package_route("", "acme", "pkg-1", "overview"),
            Some("/holdings/acme/finance/reports/statement-packages/pkg-1/overview".to_owned())
        );
        assert_eq!(
            super::statement_package_route(
                "/holdings/acme/finance/reports",
                "acme",
                "pkg-1",
                "overview"
            ),
            Some("/holdings/acme/finance/reports/statement-packages/pkg-1/overview".to_owned())
        );
        assert_eq!(
            super::statement_package_route(
                "/blitz/holdings/acme/finance/reports?access_token=synthetic",
                "acme",
                "pkg-1",
                "overview"
            ),
            Some("/blitz/holdings/acme/finance/reports/statement-packages/pkg-1/overview".to_owned())
        );
        for (current, slug, id, section) in [
            ("/holdings/other/finance/reports", "acme", "pkg-1", "overview"),
            ("/holdings/acme/finance/reports", "other", "pkg-1", "overview"),
            ("/holdings/acme/finance/reports", "acme", "has space", "overview"),
            ("/holdings/acme/finance/reports", "acme", "", "overview"),
            ("/holdings/acme/finance/reports", "acme", "pkg-1", "history"),
            ("/holdings/acme/finance/reports", "acme", "pkg-1", "Overview"),
            ("/holdings/acme/finance/reports", "acme", "pkg-1", ""),
            ("/dom/dom/holdings/acme/finance/reports", "acme", "pkg-1", "overview"),
            ("/holdings/acme/finance/sales", "acme", "pkg-1", "overview"),
        ] {
            assert_eq!(
                super::statement_package_route(current, slug, id, section),
                None,
                "{current} {slug} {id} {section}"
            );
        }
        assert_eq!(
            super::reports_route(
                "/holdings/acme/finance/reports/statement-packages/pkg-1/overview",
                "acme"
            ),
            Some("/holdings/acme/finance/reports".to_owned())
        );
        assert_eq!(
            super::reports_route("/dom/holdings/acme/finance/reports?access_token=synthetic", "acme"),
            Some("/dom/holdings/acme/finance/reports".to_owned())
        );
        assert_eq!(
            super::reports_route(
                "/holdings/acme/branches/bangkok/finance/reports/company",
                "acme"
            ),
            Some("/holdings/acme/branches/bangkok/finance/reports".to_owned())
        );
        assert_eq!(
            super::reports_route(
                "/blitz/holdings/acme/departments/sales/finance/reports/statement-packages/pkg-1/overview",
                "acme"
            ),
            Some("/blitz/holdings/acme/departments/sales/finance/reports".to_owned())
        );
        assert_eq!(
            super::reports_route(
                "/holdings/acme/branches/bangkok/departments/sales/finance/reports/company",
                "acme"
            ),
            Some("/holdings/acme/branches/bangkok/departments/sales/finance/reports".to_owned())
        );
        for current in [
            "/holdings/other/finance/reports/statement-packages/pkg-1/overview",
            "/holdings/acme/finance/sales",
            "/blitz/blitz/holdings/acme/finance/reports",
        ] {
            assert_eq!(super::reports_route(current, "acme"), None, "{current}");
        }
        assert_eq!(super::reports_route("", "has space"), None);
        for route in [
            super::sales_receipts_route("", "acme"),
            super::statement_package_route("", "acme", "pkg-1", "overview"),
            super::reports_route("", "acme"),
        ] {
            let route = route.expect("scoped route");
            assert!(!route.contains("synthetic"), "{route}");
            assert_ne!(super::entry_for("acme", Some(route.clone())), Entry::Unavailable, "{route}");
            assert_eq!(super::entry_for("other", Some(route.clone())), Entry::Unavailable, "{route}");
        }
        let source = include_str!("finance.rs");
        assert!(source.contains("let Some(route) = sales_receipt_route(&current, &sales_receipt_slug, &id) else"));
        assert!(!source.contains("route.is_none() && cfg!(target_arch = \"wasm32\")"));
        assert!(source.contains("sales_receipts_route(&current, &sales_receipt_back_slug)"));
        let back_start = source.find("let sales_receipt_back_cb").expect("receipt back callback");
        let back_end = source[back_start..]
            .find("let statement_package_back_slug")
            .expect("receipt back slice end")
            + back_start;
        let back_cb = &source[back_start..back_end];
        assert!(back_cb.contains("let Some(current) = raw_route(&sales_receipt_back_slug) else"));
        assert!(back_cb.contains("let Some(route) = sales_receipts_route(&current, &sales_receipt_back_slug) else"));
        let route_at = back_cb.find("sales_receipts_route(&current, &sales_receipt_back_slug)").expect("receipt back route");
        let tab_at = back_cb.find("sales_tab.set(").expect("receipt back tab");
        let screen_at = back_cb.find("screen.set(Screen::Sales)").expect("receipt back screen");
        assert!(route_at < tab_at, "receipt back route must build before sales_tab mutation");
        assert!(route_at < screen_at, "receipt back route must build before screen mutation");
        let pkg_back_start = source.find("let statement_package_back_cb").expect("package back callback");
        let pkg_back_end = source[pkg_back_start..]
            .find("let open_cash_forecast")
            .expect("package back slice end")
            + pkg_back_start;
        let pkg_back_cb = &source[pkg_back_start..pkg_back_end];
        assert!(pkg_back_cb.contains("let Some(current) = raw_route(&statement_package_back_slug) else"));
        assert!(pkg_back_cb.contains("let Some(route) = reports_route(&current, &statement_package_back_slug) else"));
        let pkg_route_at = pkg_back_cb.find("reports_route(&current, &statement_package_back_slug)").expect("package back route");
        let pkg_screen_at = pkg_back_cb.find("screen.set(Screen::Reports)").expect("package back screen");
        assert!(pkg_route_at < pkg_screen_at, "package back route must build before screen mutation");
        assert!(source.contains("reports_route(&current, &statement_package_back_slug)"));
        assert!(source.contains("screen.set(Screen::Sales)"));
        assert!(source.contains("screen.set(Screen::Reports)"));
        assert!(source.contains("\"Back to sales receipts\""));
        assert!(source.contains("\"Back to reports\""));
        assert!(source.contains("ERPX_FINANCE_SALES_RECEIPT_ID"));
        assert!(source.contains("ERPX_FINANCE_STATEMENT_PACKAGE_ID"));
        assert!(source.contains("statement_package_route(\"\", slug, &id, &section)"));
    }

    #[test]
    fn canonical_period_close_links_open_typed_period_in_matching_workspace() {
        let link = Entry::Link(Link::PeriodClose(
            "per-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/close/per-1",
            "/holdings/acme/finance/accounting/close/per-1/overview",
            "/holdings/acme/finance/accounting/close/per-1/overview?periodId=per-1",
            "/holdings/acme/@record/finance/accounting/close/per-1/overview",
            "/holdings/acme/@record/finance/accounting/close/per-1",
            "/holdings/acme/branches/bangkok/finance/accounting/close/per-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/close/per-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/close/per-1/overview",
            "/holdings/acme/branches/close/finance/accounting/close/per-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "close",
                Some("/holdings/close/finance/accounting/close/per-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::PeriodClose,
                Some(Link::PeriodClose("per-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/close".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_period_close(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_period_close(path, slug)"));
        assert!(source.contains("PeriodCloseRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_period_close_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/close/per-1/overview",
            "/holdings/other/@record/finance/accounting/close/per-1/overview",
            "/holdings/acme/branches//finance/accounting/close/per-1/overview",
            "/holdings/acme/branches/../finance/accounting/close/per-1/overview",
            "/holdings/acme/departments//finance/accounting/close/per-1/overview",
            "/holdings/acme/finance/accounting/close/per-1/history",
            "/holdings/acme/finance/accounting/close/per-1/Overview",
            "/holdings/acme/finance/accounting/close/per-1/overview ",
            "/holdings/acme/finance/accounting/close/per-1/overview/extra",
            "/holdings/acme/finance/accounting/close/per-1/overview/",
            "/holdings/acme/finance/accounting/close/per-1/",
            "/holdings/acme/finance/accounting/close/",
            "/holdings/acme/finance/accounting/close/has space/overview",
            "/holdings/acme/finance/accounting/close/ per-1/overview",
            "/holdings/acme/finance/accounting/close/per-1 /overview",
            "/holdings/acme/finance/accounting/close//overview",
            "/holdings/acme/finance/accounting/close/per%2F1/overview",
            "/holdings/acme/finance/accounting/close/per-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/close/per-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/close/per-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/close/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/close/per-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/close/per-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::PeriodClose,
                Some(Link::PeriodClose("per-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_asset_policy_links_open_typed_policy_in_matching_workspace() {
        let link = Entry::Link(Link::AssetPolicy(
            "pol-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview?tab=runs",
            "/holdings/acme/@record/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_asset_policy/pol-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_asset_policy/pol-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/branches/finance_asset_policy/finance/accounting/records/finance_asset_policy/pol-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_asset_policy",
                Some("/holdings/finance_asset_policy/finance/accounting/records/finance_asset_policy/pol-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::AssetPolicy,
                Some(Link::AssetPolicy("pol-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_asset_policy_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_asset_policy_record(path, slug)"));
        assert!(source.contains("AssetPolicyRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_asset_policy_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/history",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/",
            "/holdings/acme/finance/accounting/records/finance_asset_policy",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/ pol-1/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy//overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_asset_policy/pol-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_asset_policy/pol-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_asset_policy/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_asset_policy/pol-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_asset_policy/pol-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::AssetPolicy,
                Some(Link::AssetPolicy("pol-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_finance_account_links_open_typed_account_in_matching_workspace() {
        let link = Entry::Link(Link::FinanceAccount(
            "acc-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_account/acc-1",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/overview?tab=rows",
            "/holdings/acme/@record/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_account/acc-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_account/acc-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/branches/finance_account/finance/accounting/records/finance_account/acc-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_account",
                Some("/holdings/finance_account/finance/accounting/records/finance_account/acc-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::FinanceAccount,
                Some(Link::FinanceAccount("acc-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_account_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_account_record(path, slug)"));
        assert!(source.contains("FinanceAccountRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_finance_account_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/history",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/",
            "/holdings/acme/finance/accounting/records/finance_account/",
            "/holdings/acme/finance/accounting/records/finance_account",
            "/holdings/acme/finance/accounting/records/finance_account/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_account/ acc-1/overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_account//overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_account/acc-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_account/acc-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_account/acc-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_account/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_account/acc-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_account/acc-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::FinanceAccount,
                Some(Link::FinanceAccount("acc-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_statement_sources_links_open_statement_source_in_matching_workspace() {
        let link = Entry::Link(Link::StatementSource(
            "stmt-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview?tab=rows",
            "/holdings/acme/@record/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/statement_sources/stmt-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/branches/statement_sources/finance/accounting/records/statement_sources/stmt-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            entry_for(
                "statement_sources",
                Some("/holdings/statement_sources/finance/accounting/records/statement_sources/stmt-1/overview".to_owned())
            ),
            link
        );
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::StatementSource,
                Some(Link::StatementSource("stmt-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_statement_sources(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_statement_sources(path, slug)"));
    }

    #[test]
    fn canonical_statement_sources_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/other/@record/finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/branches//finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/departments//finance/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/history",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/Overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview ",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview/extra",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview/",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/",
            "/holdings/acme/finance/accounting/records/statement_sources/",
            "/holdings/acme/finance/accounting/records/statement_sources",
            "/holdings/acme/finance/accounting/records/statement_sources/has space/overview",
            "/holdings/acme/finance/accounting/records/statement_sources/ stmt-1/overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1 /overview",
            "/holdings/acme/finance/accounting/records/statement_sources//overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt%2F1/overview",
            "/holdings/acme/finance/accounting/records/statement_sources/stmt-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/statement_sources/stmt-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/statement_sources/stmt-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/statement_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/statement_sources/stmt-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/statement_sources/stmt-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::StatementSource,
                Some(Link::StatementSource("stmt-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_documents_invoice_links_open_typed_invoice_in_matching_workspace() {
        let invoice = Entry::Link(Link::Invoice("inv-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/finance/documents/invoices/inv-1",
            "/holdings/acme/finance/documents/invoices/inv-1/overview",
            "/holdings/acme/finance/documents/invoices/inv-1/overview?tab=pay",
            "/holdings/acme/@record/finance/documents/invoices/inv-1/overview",
            "/holdings/acme/branches/bangkok/finance/documents/invoices/inv-1/overview",
            "/holdings/acme/departments/sales/finance/documents/invoices/inv-1",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/documents/invoices/inv-1/overview",
            "/holdings/acme/branches/invoices/finance/documents/invoices/inv-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), invoice, "{raw}");
        }
        assert_eq!(
            entry_for(
                "invoices",
                Some("/holdings/invoices/finance/documents/invoices/inv-1/overview".to_owned())
            ),
            invoice
        );
        assert_eq!(
            follow(&Entry::Nav, &invoice),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(follow(&invoice, &invoice), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_documents_invoice(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_documents_invoice(path, slug)"));
        assert!(source.contains("Link::Invoice(id.to_owned(), section)"));
        assert!(source.contains("InvoiceRecordSection(port.0, slug, id, Some(section))"));
        assert!(source.contains("section: open_invoice_section.clone()"));
    }

    #[test]
    fn invoices_new_query_opens_create_only_for_valid_new_links() {
        let create = Entry::Section(Screen::NewInvoice);
        let list = Entry::Section(Screen::Invoices);
        for raw in [
            "/holdings/acme/finance/documents/invoices?new=1",
            "/holdings/acme/finance/documents/invoices?new=1&kind=receivable",
            "/holdings/acme/finance/documents/invoices?q=ac&status=draft&new=1",
            "/holdings/acme/branches/bangkok/finance/documents/invoices?new=1",
            "/finance/acme/documents/invoices?new=1",
            "/finance/acme/invoices?new=1",
            "/finance/acme/invoices?kind=receivable&new=1",
            "/holdings/acme/finance/documents/invoices?new=1&kind=payable",
            "/finance/acme/documents/invoices?new=1&kind=payable",
            "/finance/acme/invoices?new=1&kind=payable",
            "/finance/acme/invoices?new=1&kind=payable&chartId=chart-1",
            "/finance/acme/invoices?new=1&chartId=chart-1",
            "/holdings/acme/finance/documents/invoices?new=1&kind=receivable&chartId=chart-1",
            "/holdings/acme/finance/documents/sales/new",
            "/holdings/acme/finance/documents/sales/new?kind=invoice",
            "/holdings/acme/finance/documents/sales/new?kind=receivable",
            "/holdings/acme/finance/documents/sales/new?kind=payable&chartId=chart-1",
            "/holdings/acme/branches/bangkok/finance/documents/sales/new?kind=invoice",
            "/holdings/acme/departments/sales/finance/documents/sales/new?kind=invoice",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/sales/new",
            "/finance/acme/documents/sales/new",
            "/finance/acme/documents/sales/new?kind=invoice",
            "/finance/acme/documents/sales/new?chartId=chart-2",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), create, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/documents/invoices",
            "/holdings/acme/finance/documents/invoices?status=draft",
            "/finance/acme/documents/invoices?status=draft",
            "/finance/acme/invoices",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), list, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/documents/invoices?new=2",
            "/holdings/acme/finance/documents/invoices?new=1&new=1",
            "/holdings/acme/finance/documents/invoices?new=1&bogus=x",
            "/finance/acme/invoices?new=2",
            "/finance/acme/invoices?new=1&kind=other",
            "/finance/acme/invoices?new=1&kind=payable&kind=payable",
            "/finance/acme/invoices?new=1&kind=payable&chartId=chart-1&chartId=chart-2",
            "/finance/acme/invoices?new=1&kind=payable&chartId=",
            "/finance/acme/invoices?new=1&kind=payable&chartId=bad id",
            "/holdings/acme/finance/documents/sales/new?kind=quote",
            "/holdings/acme/finance/documents/sales/new?kind=other",
            "/holdings/acme/finance/documents/sales/new?kind=invoice&kind=invoice",
            "/holdings/acme/finance/documents/sales/new?chartId=chart-1&chartId=chart-2",
            "/holdings/acme/finance/documents/sales/new?chartId=",
            "/holdings/acme/finance/documents/sales/new?chartId=bad id",
            "/holdings/acme/finance/documents/sales/new?bogus=x",
            "/holdings/acme/finance/documents/sales/new?new=1",
            "/holdings/acme/finance/documents/sales/new?tab=receipts",
            "/finance/acme/documents/sales/new?kind=quote",
            "/finance/acme/documents/sales/new?chartId=bad id",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/invoices?new=1&kind=payable&chartId=chart-1"),
            Some(NewInvoicePreseed {
                kind: "payable".to_owned(),
                chart_id: Some("chart-1".to_owned()),
            })
        );
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/invoices?new=1"),
            Some(NewInvoicePreseed {
                kind: "receivable".to_owned(),
                chart_id: None,
            })
        );
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/invoices?new=1&chartId=chart-2#top"),
            Some(NewInvoicePreseed {
                kind: "receivable".to_owned(),
                chart_id: Some("chart-2".to_owned()),
            })
        );
        assert_eq!(new_invoice_preseed_from_raw("/finance/acme/invoices"), None);
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/invoices?new=1&kind=other"),
            None
        );
        assert_eq!(
            new_invoice_preseed_from_raw("/holdings/acme/finance/documents/sales/new?kind=invoice"),
            Some(NewInvoicePreseed {
                kind: "receivable".to_owned(),
                chart_id: None,
            })
        );
        assert_eq!(
            new_invoice_preseed_from_raw(
                "/finance/acme/documents/sales/new?kind=payable&chartId=chart-1"
            ),
            Some(NewInvoicePreseed {
                kind: "payable".to_owned(),
                chart_id: Some("chart-1".to_owned()),
            })
        );
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/documents/sales/new"),
            Some(NewInvoicePreseed {
                kind: "receivable".to_owned(),
                chart_id: None,
            })
        );
        assert_eq!(
            new_invoice_preseed_from_raw("/finance/acme/documents/sales/new?kind=quote"),
            None
        );
    }

    #[test]
    fn bank_query_opens_import_and_match_only_for_valid_links() {
        let import = Entry::Section(Screen::BankImport);
        let list = Entry::Section(Screen::Bank);
        let review = Entry::Link(Link::BankMatch("txn-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/cash/bank?new=1",
            "/holdings/acme/finance/cash/bank?chart=chart-1&new=1",
            "/finance/acme/bank?new=1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), import, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/bank?match=txn-1",
            "/finance/acme/bank?match=txn-1",
            "/finance/acme/bank?view=unmatched&match=txn-1#bank-match-title",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), review, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/bank",
            "/holdings/acme/finance/cash/bank?view=unmatched&q=fee",
            "/finance/acme/bank",
            "/finance/acme/bank?transactionCursor=abc",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), list, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/bank?new=2",
            "/holdings/acme/finance/cash/bank?new=1&new=1",
            "/holdings/acme/finance/cash/bank?new=1&bogus=x",
            "/holdings/acme/finance/cash/bank?new=1&match=txn-1",
            "/finance/acme/bank?match=",
            "/finance/acme/bank?match=txn-1&match=txn-2",
            "/finance/acme/bank?match=txn-1&bogus=x",
            "/finance/acme/bank?match=txn 1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_short_documents_invoice_links_open_typed_invoice_in_matching_workspace() {
        let invoice = Entry::Link(Link::Invoice("inv-1".to_owned(), "overview".to_owned()));
        let section = Entry::Section(Screen::Invoices);
        for raw in [
            "/finance/acme/documents/invoices",
            "/finance/acme/documents/invoices?status=draft",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), section, "{raw}");
        }
        for raw in [
            "/finance/acme/documents/invoices/inv-1",
            "/finance/acme/documents/invoices/inv-1/overview",
            "/finance/acme/documents/invoices/inv-1/overview?tab=pay",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), invoice, "{raw}");
        }
        assert_eq!(
            entry_for(
                "invoices",
                Some("/finance/invoices/documents/invoices/inv-1/overview".to_owned())
            ),
            invoice
        );
        assert_eq!(
            entry_for(
                "documents",
                Some("/finance/documents/documents/invoices/inv-1".to_owned())
            ),
            invoice
        );
        assert_eq!(
            follow(&Entry::Nav, &invoice),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(follow(&invoice, &invoice), None);
        assert_eq!(follow(&Entry::Nav, &section), Some((Screen::Invoices, None)));
        assert_eq!(follow(&section, &section), None);
        for raw in [
            "/finance/other/documents/invoices",
            "/finance/other/documents/invoices/inv-1/overview",
            "/finance/acme/documents/invoices/",
            "/finance/acme/documents/invoices/inv-1/",
            "/finance/acme/documents/invoices/inv-1/overview/",
            "/finance/acme/documents/invoices/inv-1/overview/extra",
            "/finance/acme/documents/invoices/inv-1/history",
            "/finance/acme/documents/invoices/inv-1/Overview",
            "/finance/acme/documents/invoices/has space/overview",
            "/finance/acme/documents/invoices/ inv-1/overview",
            "/finance/acme/documents/invoices//overview",
            "/finance/acme/documents/invoices/inv%2F1/overview",
            "/finance/acme/documents/invoices/inv-1/over%76iew",
            "/finance/acme/@record/documents/invoices/inv-1/overview",
            "/finance/acme/documents/invoice/inv-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/finance/acme/documents/invoices/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//documents/invoices/inv-1/overview".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("return Entry::Link(Link::Invoice(id.to_owned(), section));"));
        assert!(source.contains("return Entry::Section(Screen::Invoices);"));
    }

    #[test]
    fn canonical_cash_payment_refund_links_open_typed_records_in_matching_workspace() {
        let payment = Entry::Link(Link::Payment("pay-1".to_owned()));
        let refund = Entry::Link(Link::Refund("ref-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/cash/payments/pay-1",
            "/holdings/acme/finance/cash/payments/pay-1/overview",
            "/holdings/acme/finance/cash/payments/pay-1/overview?tab=allocations",
            "/holdings/acme/@record/finance/cash/payments/pay-1/overview",
            "/holdings/acme/branches/bangkok/finance/cash/payments/pay-1/overview",
            "/holdings/acme/departments/sales/finance/cash/payments/pay-1",
            "/holdings/acme/branches/payments/finance/cash/payments/pay-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), payment, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/refunds/ref-1",
            "/holdings/acme/finance/cash/refunds/ref-1/overview",
            "/holdings/acme/@record/finance/cash/refunds/ref-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/refunds/ref-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), refund, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &payment),
            Some((Screen::Payment, Some(Link::Payment("pay-1".to_owned()))))
        );
        assert_eq!(
            follow(&Entry::Nav, &refund),
            Some((Screen::Refund, Some(Link::Refund("ref-1".to_owned()))))
        );
        assert_eq!(follow(&payment, &payment), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_cash_payment_refund(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_cash_payment_refund(path, slug)"));
    }

    #[test]
    fn canonical_cash_refunds_list_opens_refunds_in_valid_scopes() {
        let refunds = Entry::Section(Screen::Refunds);
        for raw in [
            "/holdings/acme/finance/cash/refunds",
            "/holdings/acme/finance/cash/refunds?tab=rows",
            "/holdings/acme/@record/finance/cash/refunds",
            "/holdings/acme/branches/bangkok/finance/cash/refunds",
            "/holdings/acme/departments/sales/finance/cash/refunds",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/refunds",
            "/finance/acme/refunds",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), refunds, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &refunds),
            Some((Screen::Refunds, None))
        );
        assert_eq!(follow(&refunds, &refunds), None);
        for raw in [
            "/holdings/other/finance/cash/refunds",
            "/holdings/other/@record/finance/cash/refunds",
            "/holdings/acme/branches//finance/cash/refunds",
            "/holdings/acme/finance/cash/refunds/",
            "/holdings/acme/finance/cash/payments/",
            "/finance/other/refunds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_cash_bank_list_opens_bank_in_valid_scopes() {
        let bank = Entry::Section(Screen::Bank);
        for raw in [
            "/holdings/acme/finance/cash/bank",
            "/holdings/acme/finance/cash/bank?view=unmatched&q=rent",
            "/holdings/acme/@record/finance/cash/bank",
            "/holdings/acme/branches/bangkok/finance/cash/bank",
            "/holdings/acme/departments/sales/finance/cash/bank",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/bank",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), bank, "{raw}");
        }
        assert_eq!(follow(&Entry::Nav, &bank), Some((Screen::Bank, None)));
        assert_eq!(follow(&bank, &bank), None);
        for raw in [
            "/holdings/other/finance/cash/bank",
            "/holdings/other/@record/finance/cash/bank",
            "/holdings/acme/branches//finance/cash/bank",
            "/holdings/acme/finance/cash/bank/",
            "/holdings/acme/finance/cash/bank/extra",
            "/holdings/acme/finance/other/cash/bank",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/cash/bank".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/cash/bankx".to_owned())),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_cash_bank(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_cash_bank(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Bank))"));
    }

    #[test]
    fn canonical_documents_and_cash_links_fail_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/documents/invoices/inv-1/overview",
            "/holdings/other/finance/cash/payments/pay-1/overview",
            "/holdings/other/@record/finance/cash/refunds/ref-1/overview",
            "/holdings/acme/branches//finance/documents/invoices/inv-1/overview",
            "/holdings/acme/finance/documents/invoices/inv-1/history",
            "/holdings/acme/finance/documents/invoices/inv-1/Overview",
            "/holdings/acme/finance/documents/invoices/inv-1/overview ",
            "/holdings/acme/finance/documents/invoices/inv-1/overview/extra",
            "/holdings/acme/finance/documents/invoices/inv-1/overview/",
            "/holdings/acme/finance/documents/invoices/inv-1/",
            "/holdings/acme/finance/documents/invoices/",
            "/holdings/acme/finance/documents/invoices/has space/overview",
            "/holdings/acme/finance/documents/invoices/ inv-1/overview",
            "/holdings/acme/finance/documents/invoices/inv-1 /overview",
            "/holdings/acme/finance/documents/invoices//overview",
            "/holdings/acme/finance/documents/invoices/inv%2F1/overview",
            "/holdings/acme/finance/documents/invoices/inv-1/over%76iew",
            "/holdings/acme/finance/@record/documents/invoices/inv-1/overview",
            "/holdings/acme/@record/@record/finance/documents/invoices/inv-1/overview",
            "/holdings/acme/finance/cash/payments/pay-1/history",
            "/holdings/acme/finance/cash/payments/pay-1/Overview",
            "/holdings/acme/finance/cash/payments//overview",
            "/holdings/acme/finance/cash/payments/pay-1/overview/extra",
            "/holdings/acme/finance/cash/refunds/ref-1/history",
            "/holdings/acme/finance/cash/refunds/",
            "/holdings/acme/finance/cash/refunds/ref%2F1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/documents/invoices/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/cash/payments/pay-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/documents/invoices/inv-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))))
        );
    }

    #[test]
    fn canonical_business_cash_statement_links_open_typed_records_in_matching_workspace() {
        let bill = Entry::Link(Link::BusinessBill("bill-1".to_owned(), "overview".to_owned()));
        let contract = Entry::Link(Link::BusinessContract(
            "contract-1".to_owned(),
            "overview".to_owned(),
        ));
        let group = Entry::Link(Link::BankMatchGroup("group-1".to_owned(), "overview".to_owned()));
        let case = Entry::Link(Link::CollectionCase("case-1".to_owned(), "overview".to_owned()));
        let package =
            Entry::Link(Link::StatementPackage("pkg-1".to_owned(), "overview".to_owned()));
        let txn =
            Entry::Link(Link::BankTransaction("txn-1".to_owned(), "overview".to_owned()));
        let stmt =
            Entry::Link(Link::BankStatement("stmt-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_business_bill/bill-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_business_bill/bill-1/overview",
            "/holdings/acme/branches/finance_business_bill/finance/accounting/records/finance_business_bill/bill-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), bill, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_business_contract/contract-1",
            "/holdings/acme/finance/accounting/records/finance_business_contract/contract-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_business_contract/contract-1/overview",
            "/holdings/acme/departments/sales/@record/finance/accounting/records/finance_business_contract/contract-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), contract, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/records/bank_match_group/group-1",
            "/holdings/acme/finance/cash/records/bank_match_group/group-1/overview",
            "/holdings/acme/@record/finance/cash/records/bank_match_group/group-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/finance/cash/records/bank_match_group/group-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), group, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/records/collection_case/case-1",
            "/holdings/acme/finance/cash/records/collection_case/case-1/overview",
            "/holdings/acme/@record/finance/cash/records/collection_case/case-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), case, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/reports/statement-packages/pkg-1",
            "/holdings/acme/finance/reports/statement-packages/pkg-1/overview",
            "/holdings/acme/@record/finance/reports/statement-packages/pkg-1/overview",
            "/holdings/acme/branches/bangkok/finance/reports/statement-packages/pkg-1/overview",
            "/holdings/acme/branches/statement-packages/finance/reports/statement-packages/pkg-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), package, "{raw}");
        }
        for raw in [
            "/holdings/acme/finance/cash/records/bank_transaction/txn-1",
            "/holdings/acme/finance/cash/records/bank_transaction/txn-1/overview",
            "/holdings/acme/@record/finance/cash/records/bank_transaction/txn-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/finance/cash/records/bank_transaction/txn-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), txn, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &bill),
            Some((
                Screen::BusinessBill,
                Some(Link::BusinessBill("bill-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &contract),
            Some((
                Screen::BusinessContract,
                Some(Link::BusinessContract("contract-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &group),
            Some((
                Screen::BankMatchGroup,
                Some(Link::BankMatchGroup("group-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &case),
            Some((
                Screen::CollectionCase,
                Some(Link::CollectionCase("case-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &package),
            Some((
                Screen::StatementPackage,
                Some(Link::StatementPackage("pkg-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::Nav, &txn),
            Some((
                Screen::BankTransaction,
                Some(Link::BankTransaction("txn-1".to_owned(), "overview".to_owned()))
            ))
        );
        for raw in [
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/overview?tab=rows",
            "/holdings/acme/@record/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/@record/finance/cash/records/bank_statement/stmt-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/departments/sales/@record/finance/cash/records/bank_statement/stmt-1",
            "/holdings/acme/branches/bank_statement/finance/cash/records/bank_statement/stmt-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), stmt, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &stmt),
            Some((
                Screen::BankStatement,
                Some(Link::BankStatement("stmt-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&bill, &bill), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_business_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("fn entry_for_cash_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("fn entry_for_statement_package(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_business_record(path, slug)"));
        assert!(source.contains("entry_for_cash_record(path, slug)"));
        assert!(source.contains("entry_for_statement_package(path, slug)"));
    }

    #[test]
    fn canonical_business_cash_statement_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_business_bill/bill-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_business_contract/contract-1/overview",
            "/holdings/acme/branches//finance/cash/records/bank_match_group/group-1/overview",
            "/holdings/acme/branches/../finance/reports/statement-packages/pkg-1/overview",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/history",
            "/holdings/acme/finance/accounting/records/finance_business_contract/contract-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_business_contract/contract-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/",
            "/holdings/acme/finance/accounting/records/finance_business_contract/",
            "/holdings/acme/finance/accounting/records/finance_business_contract",
            "/holdings/acme/finance/accounting/records/finance_business_bill/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_business_bill//overview",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_business_bill/bill-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_business_bill/bill-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_business_contract/contract-1/overview",
            "/holdings/acme/finance/cash/records/bank_match_group/group-1/history",
            "/holdings/acme/finance/cash/records/bank_transaction/txn-1/history",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/history",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/Overview",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/overview/extra",
            "/holdings/acme/finance/cash/records/bank_statement/stmt-1/overview/",
            "/holdings/acme/finance/cash/records/bank_statement/",
            "/holdings/acme/finance/cash/records/bank_statement",
            "/holdings/acme/finance/cash/records/bank_statement/stmt%2F1/overview",
            "/holdings/acme/finance/cash/records/bank_statement//overview",
            "/holdings/other/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/other/@record/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/branches//finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/finance/@record/cash/records/bank_statement/stmt-1/overview",
            "/holdings/acme/@record/@record/finance/cash/records/bank_statement/stmt-1/overview",
            "/holdings/other/finance/cash/records/bank_transaction/txn-1/overview",
            "/holdings/acme/finance/cash/records/bank_transaction/txn%2F1/overview",
            "/holdings/acme/finance/cash/records/bank_transaction/",
            "/holdings/acme/finance/cash/records/bank_transaction",
            "/holdings/acme/finance/cash/records/collection_case/case-1/Overview",
            "/holdings/acme/finance/cash/records/bank_match_group/group%2F1/overview",
            "/holdings/acme/finance/cash/records/collection_case/",
            "/holdings/acme/finance/cash/records/collection_case",
            "/holdings/other/finance/cash/records/collection_case/case-1/overview",
            "/holdings/acme/finance/reports/statement-packages/pkg-1/history",
            "/holdings/acme/finance/reports/statement-packages/pkg-1/Overview",
            "/holdings/acme/finance/reports/statement-packages/pkg-1/overview/extra",
            "/holdings/acme/finance/reports/statement-packages/",
            "/holdings/acme/finance/reports/statement-packages",
            "/holdings/acme/finance/reports/statement-packages/has space/overview",
            "/holdings/acme/finance/@record/reports/statement-packages/pkg-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/cash/records/collection_case/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/reports/statement-packages/pkg-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/reports/statement-packages/pkg-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::StatementPackage,
                Some(Link::StatementPackage("pkg-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn unwired_finance_record_kinds_fail_closed_and_preserve_nav_for_near_misses() {
        for raw in ["/holdings/acme/finance/cash/supplier-batches/"] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/finance/accounting/other/finance_budget_sources/src-1/overview",
            "/holdings/acme/finance/cash/other/bank_transaction/txn-1/overview",
            "/holdings/acme/finance/cash/supplier-batchesx/batch-1/overview",
            "/holdings/acme/sales/documents/quote/q1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_group_edition(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_group_edition(path, slug)"));
    }

    #[test]
    fn canonical_supplier_batch_links_open_batch_by_id_in_matching_workspace() {
        let batch = Entry::Link(Link::SupplierBatch("batch-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/cash/supplier-batches/batch-1",
            "/holdings/acme/finance/cash/supplier-batches/batch-1/overview",
            "/holdings/acme/@record/finance/cash/supplier-batches/batch-1",
            "/holdings/acme/@record/finance/cash/supplier-batches/batch-1/overview",
            "/holdings/acme/branches/bangkok/finance/cash/supplier-batches/batch-1/overview",
            "/holdings/acme/departments/sales/@record/finance/cash/supplier-batches/batch-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), batch, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &batch),
            Some((Screen::SupplierBatch, Some(Link::SupplierBatch("batch-1".to_owned()))))
        );
        assert_eq!(follow(&batch, &batch), None);
        for raw in [
            "/holdings/other/finance/cash/supplier-batches/batch-1/overview",
            "/holdings/acme/finance/cash/supplier-batches/batch-1/history",
            "/holdings/acme/finance/cash/supplier-batches/batch-1/overview/extra",
            "/holdings/acme/finance/other/supplier-batches/batch-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/cash/supplier-batches/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_supplier_batch(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_supplier_batch(path, slug)"));
        assert!(source.contains("get_supplier_batch_detail(&detail_id)"));
        assert!(source.contains("supplier_batch_denied_note(&detail.access)"));
        assert!(source.contains("SupplierBatchView { port: view.clone(), slug: slug.clone(), id: id.clone() }"));
    }

    #[test]
    fn canonical_payments_invoices_and_supplier_batches_lists_open_in_valid_scopes() {
        let payments = Entry::Section(Screen::Payments);
        for raw in [
            "/holdings/acme/finance/cash/payments",
            "/holdings/acme/finance/cash/payments?tab=rows",
            "/holdings/acme/@record/finance/cash/payments",
            "/holdings/acme/branches/bangkok/finance/cash/payments",
            "/holdings/acme/departments/sales/finance/cash/payments",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/payments",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), payments, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &payments),
            Some((Screen::Payments, None))
        );
        assert_eq!(follow(&payments, &payments), None);
        let invoices = Entry::Section(Screen::Invoices);
        for raw in [
            "/holdings/acme/finance/documents/invoices",
            "/holdings/acme/finance/documents/invoices?status=draft",
            "/holdings/acme/@record/finance/documents/invoices",
            "/holdings/acme/branches/bangkok/finance/documents/invoices",
            "/holdings/acme/departments/sales/finance/documents/invoices",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/documents/invoices",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), invoices, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &invoices),
            Some((Screen::Invoices, None))
        );
        assert_eq!(follow(&invoices, &invoices), None);
        let batches = Entry::Section(Screen::SupplierBatches);
        for raw in [
            "/holdings/acme/finance/cash/supplier-batches",
            "/holdings/acme/finance/cash/supplier-batches?tab=rows",
            "/holdings/acme/@record/finance/cash/supplier-batches",
            "/holdings/acme/branches/bangkok/finance/cash/supplier-batches",
            "/holdings/acme/departments/sales/@record/finance/cash/supplier-batches",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), batches, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &batches),
            Some((Screen::SupplierBatches, None))
        );
        assert_eq!(follow(&batches, &batches), None);
        for raw in [
            "/holdings/other/finance/cash/payments",
            "/holdings/other/finance/documents/invoices",
            "/holdings/other/finance/cash/supplier-batches",
            "/holdings/acme/branches//finance/cash/payments",
            "/holdings/acme/branches//finance/documents/invoices",
            "/holdings/acme/branches//finance/cash/supplier-batches",
            "/holdings/acme/finance/cash/payments/",
            "/holdings/acme/finance/documents/invoices/",
            "/holdings/acme/finance/cash/supplier-batches/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("finance.rs");
        assert!(source.contains("SupplierBatchesView { port: view.clone(), slug: slug.clone() }"));
        assert!(source.contains("SupplierBatches(port.0, slug)"));
    }

    #[test]
    fn canonical_finance_obligation_links_open_obligation_in_matching_workspace() {
        let obligation = Entry::Link(Link::FinanceObligation(
            "obl-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_obligation/obl-1",
            "/holdings/acme/finance/accounting/records/finance_obligation/obl-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_obligation/obl-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_obligation/obl-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_obligation/obl-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_obligation/obl-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_obligation/obl-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), obligation, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &obligation),
            Some((
                Screen::FinanceObligation,
                Some(Link::FinanceObligation("obl-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&obligation, &obligation), None);
        for raw in [
            "/holdings/other/finance/accounting/records/finance_obligation/obl-1/overview",
            "/holdings/acme/finance/accounting/records/finance_obligation/obl-1/history",
            "/holdings/acme/finance/accounting/records/finance_obligation/",
            "/holdings/acme/finance/accounting/records/finance_obligation",
            "/holdings/acme/finance/other/records/finance_obligation/obl-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_obligation/obl-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_obligation(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_obligation(path, slug)"));
        assert!(source.contains("FinanceObligationRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_group_edition_links_open_edition_in_matching_workspace() {
        let edition = Entry::Link(Link::GroupEdition(
            "ed-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_edition/ed-1",
            "/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_edition/ed-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/dom/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/dom/holdings/acme/@record/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/blitz/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/blitz/holdings/acme/@record/finance/accounting/records/finance_group_edition/ed-1",
            "/dom/holdings/acme/finance/reports/group-editions",
            "/blitz/holdings/acme/finance/reports/group-editions",
        ] {
            let expected = if raw.contains("reports/group-editions") {
                Entry::Section(Screen::GroupEditions)
            } else {
                edition.clone()
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        for raw in [
            "/dom/holdings/other/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/blitz/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/history",
            "/dom/dom/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/dombook/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/overview",
        ] {
            let expected = if raw.starts_with("/dom/dom/") || raw.starts_with("/dombook/") {
                Entry::Nav
            } else {
                Entry::Unavailable
            };
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                expected,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &edition),
            Some((
                Screen::GroupEdition,
                Some(Link::GroupEdition("ed-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&edition, &edition), None);
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_edition/ed-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_edition/ed-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_edition/",
            "/holdings/acme/finance/accounting/records/finance_group_edition",
            "/holdings/acme/finance/other/records/finance_group_edition/ed-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_group_edition/ed-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_group_edition(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_group_edition(path, slug)"));
        assert!(source.contains("GroupEditionRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_finance_group_pair_links_open_accounting_in_matching_workspace() {
        let pair = Entry::Link(Link::GroupPair(
            "pair-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_pair/pair-1",
            "/holdings/acme/finance/accounting/records/finance_group_pair/pair-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_pair/pair-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_pair/pair-1/overview",
            "/holdings/acme/departments/sales/@record/finance/accounting/records/finance_group_pair/pair-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), pair, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &pair),
            Some((
                Screen::GroupPair,
                Some(Link::GroupPair("pair-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&pair, &pair), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_group_pair(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_group_pair(path, slug)"));
        assert!(source.contains("Link::GroupPair(id, section)"));
        assert!(source.contains("GroupPairRecordSection(port.0, slug, id, Some(section))"));
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_pair/pair-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_pair/pair-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_pair/",
            "/holdings/acme/finance/accounting/records/finance_group_pair",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_group_pair/pair-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Section(Screen::Journals)),
            Some((Screen::Journals, None))
        );
    }

    #[test]
    fn canonical_finance_asset_policy_run_links_open_run_in_matching_workspace() {
        let run = Entry::Link(Link::AssetPolicyRun(
            "run-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_asset_policy_run/run-1",
            "/holdings/acme/finance/accounting/records/finance_asset_policy_run/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_asset_policy_run/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_asset_policy_run/run-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_asset_policy_run/run-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_asset_policy_run/run-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_asset_policy_run/run-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), run, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &run),
            Some((
                Screen::AssetPolicyRun,
                Some(Link::AssetPolicyRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&run, &run), None);
        for raw in [
            "/holdings/other/finance/accounting/records/finance_asset_policy_run/run-1/overview",
            "/holdings/acme/finance/accounting/records/finance_asset_policy_run/run-1/history",
            "/holdings/acme/finance/accounting/records/finance_asset_policy_run/",
            "/holdings/acme/finance/accounting/records/finance_asset_policy_run",
            "/holdings/acme/finance/other/records/finance_asset_policy_run/run-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_asset_policy_run/run-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_asset_policy_run(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_asset_policy_run(path, slug)"));
        assert!(source.contains("Link::AssetPolicyRun(id, section)"));
        assert!(source.contains("AssetPolicyRunRecordSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_instrument_links_open_instrument_in_matching_workspace() {
        let instrument = Entry::Link(Link::Instrument(
            "inst-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_instrument/inst-1",
            "/holdings/acme/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_instrument/inst-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/acme/record-details/finance_instrument/inst-1",
            "/holdings/acme/@record/record-details/finance_instrument/inst-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), instrument, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &instrument),
            Some((
                Screen::Instrument,
                Some(Link::Instrument("inst-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&instrument, &instrument), None);
        let run = Entry::Link(Link::InstrumentRun("run-1".to_owned()));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_instrument_run/run-1",
            "/holdings/acme/finance/accounting/records/finance_instrument_run/run-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_instrument_run/run-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_instrument_run/run-1/overview",
            "/holdings/acme/record-details/finance_instrument_run/run-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), run, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &run),
            Some((Screen::InstrumentRun, Some(Link::InstrumentRun("run-1".to_owned()))))
        );
        let calc = Entry::Link(Link::CalculationRun(
            "calc-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/calculation_run/calc-1",
            "/holdings/acme/finance/accounting/records/calculation_run/calc-1/overview",
            "/holdings/acme/@record/finance/accounting/records/calculation_run/calc-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/calculation_run/calc-1/overview",
            "/holdings/acme/record-details/calculation_run/calc-1",
            "/holdings/acme/record-details/finance_business_bill/bill-1",
        ] {
            let expected = if raw.contains("finance_business_bill") {
                Entry::Link(Link::BusinessBill("bill-1".to_owned(), "overview".to_owned()))
            } else {
                calc.clone()
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &calc),
            Some((
                Screen::CalculationRun,
                Some(Link::CalculationRun("calc-1".to_owned(), "overview".to_owned()))
            ))
        );
        for raw in [
            "/holdings/other/finance/accounting/records/finance_instrument/inst-1/overview",
            "/holdings/other/record-details/finance_instrument/inst-1",
            "/holdings/acme/finance/accounting/records/finance_instrument/inst-1/history",
            "/holdings/acme/finance/accounting/records/finance_instrument_run/run-1/history",
            "/holdings/acme/finance/accounting/records/calculation_run/calc-1/history",
            "/holdings/acme/finance/accounting/records/finance_instrument/",
            "/holdings/acme/finance/accounting/records/finance_instrument",
            "/holdings/acme/record-details/finance_instrument",
            "/holdings/acme/record-details/finance_instrument/inst-1/overview",
            "/holdings/acme/record-details/finance_instrument/has space",
            "/holdings/acme/branches/bangkok/record-details/finance_instrument/inst-1",
            "/holdings/acme/finance/accounting/records/finance_book/book-1",
            "/holdings/acme/finance/accounting/records/price_list/pl-1/overview",
            "/holdings/acme/sales/accounting/records/finance_instrument/inst-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_instrument/inst-1/overview".to_owned())
            ),
            Entry::Nav
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_instrument_record(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("fn entry_for_calculation_run(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("fn entry_for_record_details(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_instrument_record(path, slug)"));
        assert!(source.contains("entry_for_record_details(path, slug)"));
        assert!(source.contains("Link::Instrument(id, section)"));
        assert!(source.contains("Link::CalculationRun(id, section)"));
        assert!(source.contains("InstrumentRecordSection(port.0, slug, id, Some(section))"));
        assert!(source.contains("InstrumentRunRecord(port.0, slug, id)"));
        assert!(source.contains("CalculationRunRecordPaneSection(port.0, slug, id, Some(section))"));
    }

    #[test]
    fn canonical_bank_profile_links_open_bank_profile_in_matching_workspace() {
        let profile = Entry::Link(Link::BankProfile(
            "prof-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/cash/records/bank_profile/prof-1",
            "/holdings/acme/finance/cash/records/bank_profile/prof-1/overview",
            "/holdings/acme/finance/cash/records/bank_profile/prof-1/overview?tab=mapping",
            "/holdings/acme/@record/finance/cash/records/bank_profile/prof-1/overview",
            "/holdings/acme/@record/finance/cash/records/bank_profile/prof-1",
            "/holdings/acme/branches/bangkok/finance/cash/records/bank_profile/prof-1/overview",
            "/holdings/acme/departments/sales/finance/cash/records/bank_profile/prof-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/cash/records/bank_profile/prof-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), profile, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &profile),
            Some((
                Screen::BankProfile,
                Some(Link::BankProfile("prof-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&profile, &profile), None);
        for raw in [
            "/holdings/other/finance/cash/records/bank_profile/prof-1/overview",
            "/holdings/acme/finance/cash/records/bank_profile/prof-1/overviewx",
            "/holdings/acme/finance/cash/records/bank_profile/",
            "/holdings/acme/finance/cash/records/bank_profile",
            "/holdings/acme/finance/other/records/bank_profile/prof-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/cash/records/bank_profile/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/cash/other/bank_profile/prof-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/sales/documents/quote/q1/overview".to_owned())
            ),
            Entry::Nav
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/cash/records/bank_profile/prof-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::BankProfile,
                Some(Link::BankProfile("prof-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("BankProfileRecordSection(port.0, slug, id, Some(section))"));
        assert!(source.contains("\"bank_profile\" => Link::BankProfile(id, section)"));
    }

    #[test]
    fn canonical_finance_recognition_links_open_finance_recognition_in_matching_workspace() {
        let recognition = Entry::Link(Link::FinanceRecognition(
            "rec-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_recognition/rec-1",
            "/holdings/acme/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/finance/accounting/records/finance_recognition/rec-1/overview?tab=rows",
            "/holdings/acme/@record/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_recognition/rec-1",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_recognition/rec-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), recognition, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &recognition),
            Some((
                Screen::FinanceRecognition,
                Some(Link::FinanceRecognition("rec-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&recognition, &recognition), None);
        for raw in [
            "/holdings/other/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/finance/accounting/records/finance_recognition/rec-1/history",
            "/holdings/acme/finance/accounting/records/finance_recognition/rec-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_recognition/",
            "/holdings/acme/finance/accounting/records/finance_recognition",
            "/holdings/acme/finance/@record/accounting/records/finance_recognition/rec-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_recognition/rec-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_recognition/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_recognition/rec-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/sales/documents/quote/q1/overview".to_owned())
            ),
            Entry::Nav
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_recognition/rec-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::FinanceRecognition,
                Some(Link::FinanceRecognition("rec-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("FinanceRecognitionRecordSection(port.0, slug, id, Some(section))"));
        assert!(source.contains("_ => Link::FinanceRecognition(id, section)"));
    }

    #[test]
    fn canonical_budget_sources_open_accounting_in_all_valid_scopes() {
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_budget_sources/src-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_budget_sources/src-1",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/branches/finance_budget_sources/finance/accounting/records/finance_budget_sources/src-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), accounting, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_budget_sources",
                Some(
                    "/holdings/finance_budget_sources/finance/accounting/records/finance_budget_sources/src-1/overview"
                        .to_owned()
                )
            ),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_budget_sources(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_budget_sources(path, slug)"));
    }

    #[test]
    fn canonical_budget_sources_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/history",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/",
            "/holdings/acme/finance/accounting/records/finance_budget_sources",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources//overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_budget_sources/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/profile",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_budget_sources/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/holdings//finance/accounting/records/finance_budget_sources/src-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_budget_sources/src-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_budget_sources/src-1/overview".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn canonical_finance_plan_opens_accounting_in_all_valid_scopes() {
        let accounting = Entry::Section(Screen::Journals);
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_plan/plan-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_plan/plan-1",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/branches/finance_plan/finance/accounting/records/finance_plan/plan-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), accounting, "{raw}");
        }
        assert_eq!(
            entry_for(
                "finance_plan",
                Some(
                    "/holdings/finance_plan/finance/accounting/records/finance_plan/plan-1/overview"
                        .to_owned()
                )
            ),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_plan(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_plan(path, slug)"));
    }

    #[test]
    fn canonical_finance_plan_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/other/@record/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/history",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/",
            "/holdings/acme/finance/accounting/records/finance_plan/",
            "/holdings/acme/finance/accounting/records/finance_plan",
            "/holdings/acme/finance/accounting/records/finance_plan/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_plan//overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_plan/plan-1/overview",
            "/holdings/acme/finance/accounting/records/finance_plan/plan-1/profile",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_plan/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(
                    "/holdings//finance/accounting/records/finance_plan/plan-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_plan/plan-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/accounting/other/finance_plan/plan-1/overview".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn documents_cash_business_views_render_owner_screens_through_typed_port() {
        let source = include_str!("finance.rs");
        for (view, owner) in [
            ("fn BusinessBillView", "BusinessBillRecord(port.0, slug, id)"),
            ("fn BusinessContractView", "ContractRecord(port.0, slug, id)"),
            ("fn BankMatchGroupView", "BankMatchGroupRecord(port.0, slug, id)"),
            ("fn BankTransactionView", "BankTransactionRecord(port.0, slug, id)"),
            ("fn BankStatementView", "BankStatementRecordSection(port.0, slug, id, Some(section))"),
            ("fn BankProfileView", "BankProfileRecordSection(port.0, slug, id, Some(section))"),
            ("fn FinanceRecognitionView", "FinanceRecognitionRecordSection(port.0, slug, id, Some(section))"),
            ("fn CollectionCaseView", "CollectionCaseRecord(port.0, slug, id)"),
            ("fn StatementPackageView", "StatementPackageRecord(port.0, slug, id)"),
            ("fn GroupEditionView", "GroupEditionRecordSection(port.0, slug, id, Some(section))"),
        ] {
            let at = source.find(view).expect("owner view");
            let body = &source[at..];
            let end = body.find("#[component]").expect("next view");
            assert!(body[..end].contains(owner), "{view}");
        }
        assert!(source.contains("Entry::Link(Link::BusinessBill(id, section))"));
        assert!(source.contains("Entry::Link(Link::BusinessContract(id, section))"));
        assert!(source.contains("Entry::Link(Link::BankMatchGroup(id, section))"));
        assert!(source.contains("Entry::Link(Link::BankTransaction(id, section))"));
        assert!(source.contains("Entry::Link(Link::BankStatement(id, section))"));
        assert!(source.contains("Entry::Link(Link::BankProfile(id, section))"));
        assert!(source.contains("Entry::Link(Link::FinanceRecognition(id, section))"));
        assert!(source.contains("Entry::Link(Link::CollectionCase(id, section))"));
        assert!(source.contains("Entry::Link(Link::StatementPackage(id, section))"));
        assert!(source.contains("Entry::Link(Link::GroupEdition(id, section))"));
        assert!(source.contains("StatementPackageRecord"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::BusinessBill =>").expect("business screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::BusinessContract =>"));
        assert!(mount.contains("Screen::BankMatchGroup =>"));
        assert!(mount.contains("Screen::BankTransaction =>"));
        assert!(mount.contains("Screen::BankStatement =>"));
        assert!(mount.contains("Screen::BankProfile =>"));
        assert!(mount.contains("Screen::FinanceRecognition =>"));
        assert!(mount.contains("Screen::CollectionCase =>"));
        assert!(mount.contains("Screen::StatementPackage =>"));
        assert!(mount.contains("Screen::GroupEdition =>"));
        assert!(mount.contains("BusinessBillView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_business_bill_section.clone() }"));
        assert!(mount.contains("BusinessContractView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_business_contract_section.clone() }"));
        assert!(mount.contains("BankMatchGroupView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_match_group_section.clone() }"));
        assert!(mount.contains("BankTransactionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_transaction_section.clone() }"));
        assert!(mount.contains("BankStatementView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_statement_section.clone() }"));
        assert!(mount.contains("BankProfileView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_bank_profile_section.clone() }"));
        assert!(mount.contains("FinanceRecognitionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_finance_recognition_section.clone() }"));
        assert!(mount.contains("CollectionCaseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_collection_case_section.clone() }"));
        assert!(mount.contains("StatementPackageView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_statement_package_section.clone() }"));
        assert!(mount.contains("GroupEditionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_edition_section.clone() }"));
        assert!(mount.contains("{business_bill_key}"));
        assert!(mount.contains("{business_contract_key}"));
        assert!(mount.contains("{bank_match_group_key}"));
        assert!(mount.contains("{bank_transaction_key}"));
        assert!(mount.contains("{bank_statement_key}"));
        assert!(mount.contains("{bank_profile_key}"));
        assert!(mount.contains("{finance_recognition_key}"));
        assert!(mount.contains("{collection_case_key}"));
        assert!(mount.contains("{statement_package_key}"));
        assert!(mount.contains("{group_edition_key}"));
    }

    #[test]
    fn canonical_accrual_tax_statement_preserve_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/accrual-policies/pol-1/overview",
            "/holdings/acme/finance/accounting/records/accrual-schedule/sched-1/overview",
            "/holdings/acme/finance/other/records/accrual_schedule/sched-1/overview",
            "/holdings/acme/finance/other/records/statement_sources/stmt-1/overview",
            "/holdings/acme/finance/accounting/records/statement_source/stmt-1/overview",
            "/holdings/acme/finance/accounting/tax/other/tax-1/overview",
            "/holdings/acme/finance/accounting/tax/entriesx/tax-1/overview",
            "/holdings/acme/finance/cash/tax/entries/tax-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn tax_and_statement_views_render_owner_screens_through_typed_port() {
        let source = include_str!("finance.rs");
        for (view, owner) in [
            ("fn TaxEntryView", "TaxEntryRecord(port.0, slug, id)"),
            ("fn TaxCorrectionView", "TaxCorrectionRecord(port.0, slug, id)"),
            ("fn TaxPackageView", "TaxPackageRecord(port.0, slug, id)"),
            (
                "fn StatementSourceView",
                "StatementSourceRecordSection(port.0, slug, id, Some(section))",
            ),
        ] {
            let at = source.find(view).expect("owner view");
            let body = &source[at..];
            let end = body.find("#[component]").expect("next view");
            assert!(body[..end].contains(owner), "{view}");
        }
        assert!(source.contains("StatementSourceRecordSection"));
        assert!(source.contains("Entry::Link(Link::TaxEntry(id, section))"));
        assert!(source.contains("Entry::Link(Link::TaxCorrection(id, section))"));
        assert!(source.contains("Entry::Link(Link::TaxPackage(id, section))"));
        assert!(source.contains("Entry::Link(Link::StatementSource(id, section))"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::TaxEntry =>").expect("tax screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::TaxEntry =>"));
        assert!(mount.contains("Screen::TaxCorrection =>"));
        assert!(mount.contains("Screen::TaxPackage =>"));
        assert!(mount.contains("Screen::StatementSource =>"));
        assert!(mount.contains("TaxEntryView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_entry_section.clone() }"));
        assert!(mount.contains("TaxCorrectionView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_correction_section.clone() }"));
        assert!(mount.contains("TaxPackageView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_tax_package_section.clone() }"));
        assert!(mount.contains("StatementSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_statement_source_section.clone() }"));
        assert!(mount.contains("{tax_entry_key}"));
        assert!(mount.contains("{tax_correction_key}"));
        assert!(mount.contains("{tax_package_key}"));
        assert!(mount.contains("{statement_source_key}"));
    }

    #[test]
    fn canonical_setup_policy_links_open_setup_in_the_matching_workspace() {
        let setup = Entry::Section(Screen::Setup);
        for raw in [
            "/holdings/acme/finance/setup/policy",
            "/holdings/acme/finance/setup/policy?chart=chart-1",
            "/holdings/acme/finance/setup/policy#policy",
            "/holdings/acme/@record/finance/setup/policy",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/policy",
            "/finance/acme/setup/policy",
            "/finance/acme/setup/policy?step=policy",
            "/finance/acme/setup",
            "/finance/acme/setup?step=policy",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), setup, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &setup),
            Some((Screen::Setup, None))
        );
        assert_eq!(follow(&setup, &setup), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/setup/policy".to_owned())
                )
            ),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_policy_fails_closed_on_bad_slug_or_section() {
        for raw in [
            "/holdings/other/finance/setup/policy",
            "/holdings/other/@record/finance/setup/policy",
            "/holdings/acme/finance/setup/policy/extra",
            "/holdings/acme/finance/setup/policy/",
            "/holdings/acme/finance/setup/policy/overview",
            "/finance/other/setup/policy",
            "/finance/acme/setup/policy/extra",
            "/finance/acme/setup/policy/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup/policy".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//setup/policy".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup/policy".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_policy_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn setup_view_renders_actual_setup_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn SetupView").expect("setup view");
        let view = &source[view_at..];
        let end = view.find("fn AppView").expect("app view");
        assert!(view[..end].contains("Setup(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::Setup =>").expect("setup screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::Setup =>"));
        assert!(mount.contains("SetupView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Setup.key()}-{stamp}"));
        assert!(source.contains("FinanceTab::Setup => Screen::Setup"));
        assert!(source.contains("entry_for_setup_policy(path, slug)"));
    }

    #[test]
    fn canonical_setup_index_links_open_setup_in_all_valid_scopes() {
        let setup = Entry::Section(Screen::Setup);
        for raw in [
            "/holdings/acme/finance/setup",
            "/holdings/acme/finance/setup?step=checklist",
            "/holdings/acme/finance/setup?step=chart&chart=chart-1",
            "/holdings/acme/finance/setup#setup",
            "/holdings/acme/branches/bangkok/finance/setup",
            "/holdings/acme/departments/sales/finance/setup?step=policy",
            "/holdings/acme/branches/bangkok/departments/sales/finance/setup",
            "/holdings/acme/@record/finance/setup",
            "/holdings/acme/branches/bangkok/@record/finance/setup",
            "/holdings/acme/departments/sales/@record/finance/setup?step=policy",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup",
            "/finance/acme/setup",
            "/holdings/acme/finance/setup/profile",
            "/holdings/acme/@record/finance/setup/profile",
            "/holdings/acme/branches/bangkok/finance/setup/profile",
            "/holdings/acme/departments/sales/finance/setup/profile",
            "/finance/acme/setup/profile",
            "/holdings/acme/finance/setup/chart",
            "/holdings/acme/finance/setup/chart?chart=chart-1",
            "/holdings/acme/@record/finance/setup/chart",
            "/holdings/acme/branches/bangkok/finance/setup/chart",
            "/holdings/acme/departments/sales/finance/setup/chart",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/chart",
            "/finance/acme/setup/chart",
            "/finance/acme/setup/chart?step=chart",
            "/holdings/acme/finance/setup/tools",
            "/holdings/acme/@record/finance/setup/tools",
            "/holdings/acme/branches/bangkok/finance/setup/tools",
            "/holdings/acme/departments/sales/finance/setup/tools",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/tools",
            "/finance/acme/setup/tools",
            "/holdings/acme/finance/setup/ai",
            "/holdings/acme/@record/finance/setup/ai",
            "/holdings/acme/branches/bangkok/finance/setup/ai",
            "/holdings/acme/departments/sales/finance/setup/ai",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/ai",
            "/finance/acme/setup/ai",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), setup, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &setup),
            Some((Screen::Setup, None))
        );
        assert_eq!(follow(&setup, &setup), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/setup".to_owned())
                )
            ),
            Some((Screen::Setup, None))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_setup_index(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_setup_index(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Setup))"));
    }

    #[test]
    fn canonical_setup_index_fails_closed_on_bad_slug_scope_or_section() {
        for raw in [
            "/holdings/other/finance/setup",
            "/holdings/other/@record/finance/setup",
            "/holdings/other/branches/bangkok/finance/setup",
            "/holdings/other/departments/sales/finance/setup",
            "/holdings/acme/branches//finance/setup",
            "/holdings/acme/branches/../finance/setup",
            "/holdings/acme/departments//finance/setup",
            "/holdings/acme/branches/bangkok/departments//finance/setup",
            "/holdings/acme/finance/setup/",
            "/holdings/acme/finance/setup/profile/extra",
            "/holdings/acme/finance/setup/tools/extra",
            "/holdings/other/finance/setup/tools",
            "/finance/other/setup/tools",
            "/finance/acme/setup/tools/extra",
            "/holdings/acme/finance/setup/chart/extra",
            "/holdings/acme/finance/setup/chart/",
            "/holdings/other/finance/setup/chart",
            "/holdings/other/finance/setup/profile",
            "/holdings/other/finance/setup/ai",
            "/holdings/acme/finance/setup/ai/extra",
            "/holdings/acme/finance/setup/ai/",
            "/finance/other/setup/ai",
            "/finance/acme/setup/ai/extra",
            "/holdings/acme/finance/setup/bogus",
            "/holdings/acme/finance/setup/policyx",
            "/holdings/acme/branches/bangkok/finance/setup/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings//finance/setup".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_index_preserves_nav_for_sibling_and_unrelated_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme/branches/bangkok/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_setup_books_links_open_books_in_matching_workspace() {
        let books = Entry::Section(Screen::Books);
        for raw in [
            "/holdings/acme/finance/setup/books",
            "/holdings/acme/finance/setup/books?step=books",
            "/holdings/acme/@record/finance/setup/books",
            "/holdings/acme/branches/bangkok/finance/setup/books",
            "/holdings/acme/departments/sales/finance/setup/books",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/books",
            "/finance/acme/setup/books",
            "/finance/acme/books",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), books, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &books),
            Some((Screen::Books, None))
        );
        assert_eq!(follow(&books, &books), None);
        for raw in [
            "/holdings/other/finance/setup/books",
            "/holdings/other/@record/finance/setup/books",
            "/holdings/acme/finance/setup/books/",
            "/holdings/acme/finance/setup/books/extra",
            "/holdings/acme/branches//finance/setup/books",
            "/finance/other/setup/books",
            "/finance/acme/setup/books/extra",
            "/finance/acme/setup/books/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup/books".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//setup/books".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup/books".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Books, None))
        );
        let source = include_str!("finance.rs");
        let view_at = source.find("fn BooksView").expect("books view");
        let view = &source[view_at..];
        let end = view.find("fn AppView").expect("app view");
        assert!(view[..end].contains("BookMappings(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Books =>"));
        assert!(mount.contains("BooksView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Books.key()}-{stamp}"));
        assert!(source.contains("FinanceTab::Books => Screen::Books"));
    }

    #[test]
    fn canonical_thai_documents_index_opens_setup_in_matching_workspace() {
        for raw in [
            "/holdings/acme/finance/setup/thai-documents",
            "/holdings/acme/finance/setup/thai-documents?x=1",
            "/holdings/acme/@record/finance/setup/thai-documents",
            "/holdings/acme/branches/bangkok/finance/setup/thai-documents",
            "/holdings/acme/departments/sales/finance/setup/thai-documents",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/thai-documents",
            "/finance/acme/setup/thai-documents",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(Screen::Setup),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/finance/setup/thai-documents",
            "/holdings/acme/finance/setup/thai-documents/",
            "/holdings/acme/branches//finance/setup/thai-documents",
            "/finance/other/setup/thai-documents",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &Entry::Section(Screen::Setup)),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_reports_index_and_setup_checklist_open_sections_in_matching_workspace() {
        let reports = Entry::Section(Screen::Reports);
        for raw in [
            "/holdings/acme/finance/reports",
            "/holdings/acme/finance/reports?tab=rows",
            "/holdings/acme/finance/reports#reports",
            "/holdings/acme/@record/finance/reports",
            "/holdings/acme/branches/bangkok/finance/reports",
            "/holdings/acme/departments/sales/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales/finance/reports",
            "/holdings/acme/branches/bangkok/@record/finance/reports",
            "/holdings/acme/departments/sales/@record/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/reports",
            "/holdings/acme/branches/bangkok/finance/reports/company",
            "/holdings/acme/departments/sales/finance/reports/company",
            "/holdings/acme/branches/bangkok/departments/sales/finance/reports/company",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/reports/company",
            "/finance/acme/reports",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), reports, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &reports),
            Some((Screen::Reports, None))
        );
        assert_eq!(follow(&reports, &reports), None);
        let setup = Entry::Section(Screen::Setup);
        for raw in [
            "/holdings/acme/finance/setup/checklist",
            "/holdings/acme/finance/setup/checklist?step=checklist",
            "/holdings/acme/@record/finance/setup/checklist",
            "/holdings/acme/branches/bangkok/finance/setup/checklist",
            "/holdings/acme/departments/sales/finance/setup/checklist",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/setup/checklist",
            "/finance/acme/setup/checklist",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), setup, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &setup),
            Some((Screen::Setup, None))
        );
        assert_eq!(follow(&setup, &setup), None);
    }

    #[test]
    fn canonical_reports_index_and_setup_checklist_fail_closed_on_bad_slug_scope_or_tail() {
        for raw in [
            "/holdings/other/finance/reports",
            "/holdings/other/@record/finance/reports",
            "/holdings/other/branches/bangkok/finance/reports",
            "/holdings/acme/branches//finance/reports",
            "/holdings/acme/branches/../finance/reports",
            "/holdings/acme/departments//finance/reports",
            "/holdings/acme/branches/Bangkok/finance/reports",
            "/holdings/acme/branches/bangkok.v2/finance/reports",
            "/holdings/acme/departments/Sales/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales.v2/finance/reports",
            "/holdings/acme/branches//finance/reports/company",
            "/holdings/other/branches/bangkok/finance/reports/company",
            "/holdings/acme/finance/reports?recordSection=history",
            "/holdings/acme/finance/reports?RECORDSECTION=overview",
            "/holdings/acme/finance/reports?recordSection%20=overview",
            "/holdings/acme/finance/reports?x=1;recordSection=history",
            "/holdings/acme/finance/reports?recordSection=overview&recordSection=overview",
            "/holdings/acme/finance/reports?%72ecordSection=overview",
            "/holdings/acme/finance/reports#recordSection=history",
            "/holdings/acme/finance/reports?tab=rows#recordSection=history",
            "/holdings/other/finance/setup/checklist",
            "/holdings/other/@record/finance/setup/checklist",
            "/holdings/acme/finance/setup/checklist/",
            "/holdings/acme/finance/setup/checklist/extra",
            "/holdings/acme/branches//finance/setup/checklist",
            "/finance/other/setup/checklist",
            "/finance/acme/setup/checklist/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/reports".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup/checklist".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("ACME", Some("/holdings/ACME/finance/reports".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/reports/company".to_owned())),
            Entry::Section(Screen::Reports)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/reports/company?recordSection=history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/reports/company/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/reports/".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup/checklist".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_list_indexes_open_sections_in_matching_workspace() {
        for (raw, screen) in [
            ("/holdings/acme/finance/accounting/book-adjustments", Screen::BookAdjustments),
            ("/holdings/acme/@record/finance/accounting/book-adjustments", Screen::BookAdjustments),
            ("/holdings/acme/branches/bangkok/finance/accounting/engines", Screen::Engines),
            ("/holdings/acme/departments/sales/finance/accounting/instruments", Screen::Instruments),
            ("/holdings/acme/finance/documents/due-drafts", Screen::DueDrafts),
            ("/holdings/acme/finance/documents/contracts", Screen::Contracts),
            ("/holdings/acme/finance/cash/collections", Screen::Collections),
            ("/holdings/acme/finance/reports/group", Screen::GroupFinance),
            ("/holdings/acme/finance/reports/group-editions", Screen::GroupEditions),
            ("/holdings/acme/finance/setup/thai-tax", Screen::ThaiTax),
            ("/holdings/acme/finance/setup/expenses", Screen::ExpenseSetup),
            ("/finance/acme/book-adjustments", Screen::BookAdjustments),
            ("/finance/acme/engines", Screen::Engines),
            ("/finance/acme/instruments", Screen::Instruments),
            ("/finance/acme/due-drafts", Screen::DueDrafts),
            ("/finance/acme/collections", Screen::Collections),
            ("/finance/acme/contracts", Screen::Contracts),
            ("/finance/acme/documents/due-drafts", Screen::DueDrafts),
            ("/finance/acme/documents/contracts", Screen::Contracts),
            ("/finance/acme/accounting/book-adjustments", Screen::BookAdjustments),
            ("/finance/acme/accounting/engines", Screen::Engines),
            ("/finance/acme/accounting/instruments", Screen::Instruments),
            ("/finance/acme/cash/collections", Screen::Collections),
            ("/finance/acme/reports/company", Screen::Reports),
            ("/finance/acme/reports/group", Screen::GroupFinance),
            ("/finance/acme/reports/group-editions", Screen::GroupEditions),
            ("/finance/acme/setup/thai-tax", Screen::ThaiTax),
            ("/finance/acme/setup/expenses", Screen::ExpenseSetup),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(screen),
                "{raw}"
            );
            assert_eq!(
                follow(&Entry::Nav, &Entry::Section(screen)),
                Some((screen, None)),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/finance/accounting/book-adjustments",
            "/holdings/other/finance/documents/contracts",
            "/holdings/other/finance/cash/collections",
            "/holdings/other/finance/reports/group",
            "/holdings/other/finance/setup/thai-tax",
            "/holdings/acme/finance/accounting/book-adjustments/extra",
            "/holdings/acme/finance/documents/due-drafts/draft-1",
            "/holdings/acme/finance/cash/collections/case-1",
            "/holdings/acme/finance/reports/group/extra",
            "/holdings/acme/finance/reports/group-editions/ed-1/jrn-1",
            "/holdings/acme/finance/setup/thai-tax/extra",
            "/holdings/acme/finance/setup/expenses/mapping",
            "/holdings/acme/branches//finance/accounting/engines",
            "/finance/other/engines",
            "/finance/acme/accounting/engines/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("finance.rs");
        for screen in [
            "Screen::BookAdjustments =>",
            "Screen::Engines =>",
            "Screen::DueDrafts =>",
            "Screen::Collections =>",
            "Screen::Contracts =>",
            "Screen::Instruments =>",
            "Screen::GroupFinance =>",
            "Screen::GroupEditions =>",
            "Screen::ThaiTax =>",
            "Screen::ExpenseSetup =>",
        ] {
            assert!(source.contains(screen), "{screen}");
        }
        assert!(source.contains("BookAdjustments(port.0, slug)"));
        assert!(source.contains("Engines(port.0, slug)"));
        assert!(source.contains("DueDrafts(port.0, slug)"));
        assert!(source.contains("Collections(port.0, slug)"));
        assert!(source.contains("Contracts(port.0, slug)"));
        assert!(source.contains("Instruments(port.0, slug)"));
        assert!(source.contains("GroupFinance(port.0, slug)"));
        assert!(source.contains("GroupEditions(port.0, slug)"));
        assert!(source.contains("ThaiTax(port.0, slug)"));
        assert!(source.contains("ExpenseSetup(port.0, slug)"));
    }

    #[test]
    fn canonical_thai_document_links_open_thai_document_in_matching_workspace() {
        let doc = Entry::Link(Link::ThaiDocument("doc-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/finance/setup/thai-documents/doc-1",
            "/holdings/acme/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/@record/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/branches/bangkok/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/departments/sales/@record/finance/setup/thai-documents/doc-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/branches/thai-documents/finance/setup/thai-documents/doc-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), doc, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &doc),
            Some((
                Screen::ThaiDocument,
                Some(Link::ThaiDocument("doc-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&doc, &doc), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_thai_document(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_thai_document(path, slug)"));
        let at = source.find("fn ThaiDocumentView").expect("owner view");
        let body = &source[at..];
        let end = body.find("#[component]").expect("next view");
        assert!(body[..end].contains("ThaiDocumentRecord(port.0, slug, id)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::ThaiDocument =>"));
        assert!(mount.contains("ThaiDocumentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_thai_document_section.clone() }"));
        assert!(mount.contains("{thai_document_key}"));
    }

    #[test]
    fn canonical_thai_document_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/setup/thai-documents/doc-1/overview",
            "/holdings/other/@record/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/branches//finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/branches/../finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/finance/setup/thai-documents/doc-1/history",
            "/holdings/acme/finance/setup/thai-documents/doc-1/Overview",
            "/holdings/acme/finance/setup/thai-documents/doc-1/overview ",
            "/holdings/acme/finance/setup/thai-documents/doc-1/overview/extra",
            "/holdings/acme/finance/setup/thai-documents/doc-1/overview/",
            "/holdings/acme/finance/setup/thai-documents/doc-1/",
            "/holdings/acme/finance/setup/thai-documents/",
            "/holdings/acme/finance/setup/thai-documents/has space/overview",
            "/holdings/acme/finance/setup/thai-documents//overview",
            "/holdings/acme/finance/setup/thai-documents/doc%2F1/overview",
            "/holdings/acme/finance/setup/thai-documents/doc-1/over%76iew",
            "/holdings/acme/finance/@record/setup/thai-documents/doc-1/overview",
            "/holdings/acme/@record/@record/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/@record/finance/@record/setup/thai-documents/doc-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/setup/thai-documents/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup/thai-documents/doc-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup/thai-documents/doc-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::ThaiDocument,
                Some(Link::ThaiDocument("doc-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_today_index_links_open_today_in_all_valid_scopes() {
        let today = Entry::Section(Screen::Today);
        for raw in [
            "/holdings/acme/finance/today",
            "/holdings/acme/finance/today?view=today",
            "/holdings/acme/finance/today#today",
            "/holdings/acme/branches/bangkok/finance/today",
            "/holdings/acme/departments/sales/finance/today?view=today",
            "/holdings/acme/branches/bangkok/departments/sales/finance/today",
            "/holdings/acme/@record/finance/today",
            "/holdings/acme/branches/bangkok/@record/finance/today",
            "/holdings/acme/departments/sales/@record/finance/today",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/today",
            "/finance/acme/today",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), today, "{raw}");
        }
        assert_eq!(follow(&Entry::Nav, &today), Some((Screen::Today, None)));
        assert_eq!(follow(&today, &today), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/today".to_owned())
                )
            ),
            Some((Screen::Today, None))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_today_index(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_today_index(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Today))"));
    }

    #[test]
    fn canonical_today_index_fails_closed_on_bad_slug_scope_or_section() {
        for raw in [
            "/holdings/other/finance/today",
            "/holdings/other/@record/finance/today",
            "/holdings/other/branches/bangkok/finance/today",
            "/holdings/other/departments/sales/finance/today",
            "/holdings/acme/branches//finance/today",
            "/holdings/acme/branches/../finance/today",
            "/holdings/acme/departments//finance/today",
            "/holdings/acme/branches/bangkok/departments//finance/today",
            "/holdings/acme/finance/today/",
            "/holdings/acme/finance/today/extra",
            "/holdings/other/finance/today/waiting",
            "/holdings/other/@record/finance/today/waiting",
            "/holdings/acme/finance/today/waiting/extra",
            "/holdings/acme/finance/today/waiting/",
            "/holdings/acme/branches//finance/today/waiting",
            "/holdings/acme/branches/../finance/today/waiting",
            "/finance/other/today/waiting",
            "/holdings/acme/branches/bangkok/finance/today/",
            "/finance/other/today",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings//finance/today".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/today".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/today".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Today, None))
        );
    }

    #[test]
    fn canonical_today_waiting_index_opens_waiting_view_in_all_valid_scopes() {
        let waiting = Entry::Section(Screen::TodayWaiting);
        for raw in [
            "/holdings/acme/finance/today/waiting",
            "/holdings/acme/finance/today/waiting?view=waiting",
            "/holdings/acme/@record/finance/today/waiting",
            "/holdings/acme/branches/bangkok/finance/today/waiting",
            "/holdings/acme/departments/sales/finance/today/waiting",
            "/holdings/acme/branches/bangkok/departments/sales/finance/today/waiting",
            "/holdings/acme/branches/bangkok/@record/finance/today/waiting",
            "/holdings/acme/departments/sales/@record/finance/today/waiting",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/today/waiting",
            "/finance/acme/today/waiting",
            "/finance/acme/today/waiting?view=waiting",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), waiting, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &waiting),
            Some((Screen::TodayWaiting, None))
        );
        assert_eq!(follow(&waiting, &waiting), None);
        let source = include_str!("finance.rs");
        assert!(source.contains("Entry::Section(Screen::TodayWaiting)"));
        assert!(source.contains("p.0.get_today_waiting().await"));
        assert!(source.contains("waiting.items.iter().map(today_team_row).collect()"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::TodayWaiting =>"));
        assert!(mount.contains("TodayWaitingView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::TodayWaiting.key()}-{stamp}"));
    }

    #[test]
    fn canonical_today_index_preserves_nav_for_sibling_and_unrelated_paths() {
        for raw in [
            "/holdings/acme/finance/todayx",
            "/holdings/acme/finance/documents",
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme/branches/bangkok/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn reports_view_renders_actual_reports_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn ReportsView").expect("reports view");
        let view = &source[view_at..];
        let end = view.find("fn AppView").expect("app view");
        assert!(view[..end].contains("Reports(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Reports =>"));
        assert!(mount.contains("ReportsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Reports.key()}-{stamp}"));
        assert!(source.contains("FinanceTab::Reports => Screen::Reports"));
        assert!(source.contains("entry_for_report_row(path, slug, query)"));
    }

    #[test]
    fn today_view_renders_shared_today_screen_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn TodayView").expect("today view");
        let view = &source[view_at..];
        let end = view.find("#[cfg(test)]").expect("tests");
        assert!(view[..end].contains("TodayScreen(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Today =>"));
        assert!(mount.contains("TodayView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Today.key()}-{stamp}"));
        assert!(mount.contains("Entry::Section(screen) => *screen"));
    }

    #[test]
    fn same_window_navigation_follows_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        let journal = entry_for("acme", Some("/finance/acme/journal/jrn-1".to_owned()));
        assert_eq!(
            follow(&first, &journal),
            Some((Screen::Journal, Some(Link::Journal("jrn-1".to_owned()))))
        );
        let payment = entry_for("acme", Some("/finance/acme/payment/pay-1".to_owned()));
        assert_eq!(
            follow(&first, &payment),
            Some((Screen::Payment, Some(Link::Payment("pay-1".to_owned()))))
        );
        let refund = entry_for("acme", Some("/finance/acme/refund/ref-1".to_owned()));
        assert_eq!(
            follow(&first, &refund),
            Some((Screen::Refund, Some(Link::Refund("ref-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(follow(&journal, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let malformed = entry_for("acme", Some("/finance/acme/invoice/has space".to_owned()));
        assert_eq!(malformed, Entry::Unavailable);
        assert_eq!(follow(&first, &malformed), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned(), "overview".to_owned()))))
        );
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("finance.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        let first = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/finance/acme/journal/jrn-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Journal, Some(Link::Journal("jrn-2".to_owned()))))
        );
    }

    #[test]
    fn rove_arrow_down_and_right_move_to_the_next_tab() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(0, 3, &down), Some(1));
        assert_eq!(rove(1, 3, &down), Some(2));
        assert_eq!(rove(0, 3, &right), Some(1));
        assert_eq!(rove(1, 3, &right), Some(2));
    }

    #[test]
    fn rove_arrow_down_and_right_wrap_from_the_last_tab_to_the_first() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(2, 3, &down), Some(0));
        assert_eq!(rove(2, 3, &right), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_move_to_the_previous_tab() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(2, 3, &up), Some(1));
        assert_eq!(rove(1, 3, &left), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_wrap_from_the_first_tab_to_the_last() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(0, 3, &up), Some(2));
        assert_eq!(rove(0, 3, &left), Some(2));
    }

    #[test]
    fn rove_home_and_end_move_to_the_first_and_last_tab() {
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(1, 3, &home), Some(0));
        assert_eq!(rove(1, 3, &end), Some(2));
        assert_eq!(rove(0, 3, &home), Some(0));
        assert_eq!(rove(2, 3, &end), Some(2));
    }

    #[test]
    fn rove_ignores_keys_that_keep_their_existing_meaning() {
        for key in [
            Key::Named(NamedKey::Tab),
            Key::Named(NamedKey::Escape),
            Key::Named(NamedKey::Enter),
        ] {
            assert_eq!(rove(1, 3, &key), None);
        }
    }

    #[test]
    fn rove_on_empty_and_single_tab_groups() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(0, 0, &down), None);
        assert_eq!(rove(0, 0, &home), None);
        assert_eq!(rove(0, 1, &down), Some(0));
        assert_eq!(rove(0, 1, &up), Some(0));
        assert_eq!(rove(0, 1, &end), Some(0));
    }

    #[test]
    fn rove_with_a_stale_current_index_restarts_from_an_edge() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);

        assert_eq!(rove(9, 3, &down), Some(0));
        assert_eq!(rove(9, 3, &up), Some(2));
    }

    #[test]
    fn rove_walks_the_screen_tab_bar_and_back() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let mut current = 0usize;

        for expected in (1..SCREEN_TAB_IDS.len()).chain([0]) {
            current = rove(current, SCREEN_TAB_IDS.len(), &down).unwrap();
            assert_eq!(current, expected);
        }
        for expected in (0..SCREEN_TAB_IDS.len()).rev() {
            current = rove(current, SCREEN_TAB_IDS.len(), &up).unwrap();
            assert_eq!(current, expected);
        }
    }

    #[test]
    fn standalone_mount_bootstraps_its_port_before_rendering_tiles() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        let resolved = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpFinancePort::new").expect("port");
        let tiles = mount.find("HomeView").expect("tiles");
        assert!(boot < resolved && resolved < gate_at && gate_at < port_at && port_at < tiles);
        assert!(mount.contains("gate(resolved)"));
        assert!(mount.contains("HttpFinancePort::new"));
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains("if let Some(user_id) = &scope.user"));
        assert!(mount.contains("http.with_context_user(user_id.clone())"));
        assert_eq!(
            mount
                .matches(".with_document_transport(bytes)")
                .count(),
            1
        );
        assert!(mount.contains(
            "erpx_ui::live_transport().finance_upload_transport(&scope.base, &scope.slug)"
        ));
        assert!(mount.contains("scope.context.company().to_owned()"));
        assert!(!mount.contains(".with_context(context)"));
        assert!(mount.contains("Sign in required"));
        assert!(!mount.contains("let Some(port)"));
        assert!(!mount.contains("standalone_finance_port"));
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        let memo_at = mount.find("let mut memo = use_signal({").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        assert!(gate_at < memo_at && memo_at < gate_return_at);
        assert!(gate_return_at < build_at && build_at < port_at);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("memoized finance port"));
        assert!(mount.contains("let scope = scoped.expect(\"open gate carries a port scope\");"));
        assert!(!mount.contains("let port: Arc<dyn FinancePort> = Arc::new(http);"));
    }

    #[test]
    fn port_scope_stable_until_user_header_or_context_changes() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let headers = vec![("cookie".to_owned(), "session-a".to_owned())];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, Some("u-2"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &[("cookie".to_owned(), "session-b".to_owned())],
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("https://api.example.test", "acme", &headers, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "beacon", &headers, &context, Some("u-1"))
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            context.clone().with_proof("proof-b"),
            context.clone().with_module("other"),
            context.clone().with_destination("other"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn denied_finance_session_never_falls_back_to_the_env_context() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let forbidden = Err(erpx_client::HttpError::Status {
            status: 403,
            code: "HTTP_ERROR".to_owned(),
            message: "denied".to_owned(),
        });
        let denied = crate::select::bootstrap_result_denied(&forbidden, None, false, false);
        assert!(denied);
        for live in [None, Some(fallback.clone())] {
            let resolved =
                crate::select::resolve_context(live, Some(fallback.clone()), denied);
            assert_eq!(resolved, Err(()));
            assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        }
        let offline = Err(erpx_client::HttpError::Transport(
            "connection refused".to_owned(),
        ));
        let admitted = crate::select::bootstrap_result_denied(&offline, None, false, false);
        assert!(!admitted);
        let resolved =
            crate::select::resolve_context(None, Some(fallback.clone()), admitted);
        assert_eq!(resolved, Ok(Some(fallback.clone())));
        let Gate::Open(open) = gate(resolved.ok().flatten()) else {
            panic!("admitted fallback context must open the gate");
        };
        assert_eq!(open, fallback);
        assert_eq!(
            detail_stamp(&open, Some("u-1")),
            detail_stamp(&fallback, Some("u-1"))
        );
        let Gate::Open(live_open) = gate(
            crate::select::resolve_context(Some(fallback.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten(),
        ) else {
            panic!("admitted live context must open the gate");
        };
        assert_eq!(live_open, fallback);
        assert_eq!(
            detail_stamp(&live_open, Some("u-1")),
            detail_stamp(&fallback, Some("u-1"))
        );
    }

    #[test]
    fn changed_context_stamps_fail_closed() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for fallback in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            ),
        ] {
            let fallback = fallback.expect("context");
            let resolved =
                crate::select::resolve_context(Some(live.clone()), Some(fallback), false);
            assert_eq!(resolved, Err(()));
            assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        }
        let resolved =
            crate::select::resolve_context(Some(live.clone()), Some(live.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("unchanged live and fallback stamps must open the gate");
        };
        assert_eq!(open, live);
        assert_eq!(
            detail_stamp(&open, Some("u-1")),
            detail_stamp(&live, Some("u-1"))
        );
    }

    #[test]
    fn screen_tab_button_ids_are_unique_for_every_tab() {
        assert_eq!(SCREEN_TAB_IDS.len(), Screen::all().len());
        let edition = Screen::all()
            .iter()
            .position(|screen| *screen == Screen::GroupEdition)
            .expect("group edition screen missing");
        assert_eq!(SCREEN_TAB_IDS.get(edition), Some(&"fx-fin-launcher-tab-49"));
        let mut seen = std::collections::HashSet::new();
        for id in SCREEN_TAB_IDS {
            assert!(
                id.starts_with("fx-fin-launcher-tab-"),
                "tab id {id} lacks fx-fin-launcher-tab- prefix"
            );
            assert!(seen.insert(id), "duplicate screen tab id {id}");
        }
    }

    #[test]
    fn detail_stamp_changes_with_role_or_user_and_is_stable_otherwise() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = detail_stamp(&base, Some("u-1"));
        assert_eq!(stamp, detail_stamp(&base, Some("u-1")));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                None,
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                None,
            )
            .expect("context"),
        ] {
            assert_ne!(stamp, detail_stamp(&changed, Some("u-1")));
        }
        assert_ne!(stamp, detail_stamp(&base, Some("u-2")));
        assert_ne!(stamp, detail_stamp(&base, None));
        let left = erpx_client::Context::new(
            "co-a",
            "b",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let right = erpx_client::Context::new(
            "co",
            "a-b",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            detail_stamp(&left, Some("u-1")),
            detail_stamp(&right, Some("u-1"))
        );
        assert_ne!(
            detail_stamp(&base.clone().with_module("fin-a"), Some("u-1")),
            detail_stamp(&base.clone().with_module("fin-b"), Some("u-1"))
        );
        assert_ne!(
            detail_stamp(&base.clone().with_destination("dest-a"), Some("u-1")),
            detail_stamp(&base.clone().with_destination("dest-b"), Some("u-1"))
        );
        assert_ne!(
            stamp,
            detail_stamp(&base.clone().with_proof("proof-a"), Some("u-1"))
        );
        assert_eq!(
            detail_stamp(&base.clone().with_proof("proof-a"), Some("u-1")),
            detail_stamp(&base.clone().with_proof("proof-b"), Some("u-1"))
        );
    }

    #[test]
    fn deep_link_ledger_remounts_on_new_assignment_after_bootstrap() {
        let bootstrap = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let entry = entry_for(
            "acme",
            Some("/finance/acme/journal/jrn-1".to_owned()),
        );
        let Entry::Link(Link::Journal(id)) = &entry else {
            panic!("journal deep link must open a journal");
        };
        assert_eq!(id, "jrn-1");
        let stamp = detail_stamp(&bootstrap, Some("u-1"));
        assert_eq!(stamp, detail_stamp(&bootstrap, Some("u-1")));
        let ledger_key = format!("{}-{stamp}", Screen::Journals.key());
        let record_key = detail_key("journal", id, &stamp);
        assert_eq!(
            record_key,
            detail_key("journal", id, &detail_stamp(&bootstrap, Some("u-1")))
        );
        assert_eq!(
            ledger_key,
            format!(
                "{}-{}",
                Screen::Journals.key(),
                detail_stamp(&bootstrap, Some("u-1"))
            )
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let next = detail_stamp(&changed, Some("u-1"));
            assert_ne!(record_key, detail_key("journal", id, &next));
            assert_ne!(ledger_key, format!("{}-{next}", Screen::Journals.key()));
        }
        assert_ne!(
            record_key,
            detail_key("journal", id, &detail_stamp(&bootstrap, Some("u-2")))
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("detail_stamp(&context, held_user.as_deref())"));
        assert!(mount.contains("detail_key(\n        \"journal\""));
        assert!(mount.contains("key: \"{journal_key}\""));
        assert!(mount.contains("detail_key(\n        \"invoice\""));
        assert!(mount.contains("detail_key(\n        \"payment\""));
        assert!(mount.contains("detail_key(\n        \"refund\""));
        assert!(mount.contains("{Screen::Journals.key()}-{stamp}"));
        assert!(!mount.contains("port.read()"));
        assert!(!mount.contains("key: \"fin-journal-{id}\""));
        assert!(!mount.contains("key: \"fin-invoice-{id}\""));
    }

    #[test]
    fn receipt_and_bank_statement_state_reset_on_scope_stamp_change() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = detail_stamp(&base, Some("u-1"));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            assert_ne!(stamp, detail_stamp(&changed, Some("u-1")));
        }
        assert_ne!(stamp, detail_stamp(&base, Some("u-2")));
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/documents/sales/receipts/rcpt-1".to_owned())
            ),
            Entry::Link(Link::SalesReceipt("rcpt-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/finance/cash/records/bank_statement/stmt-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::BankStatement(
                "stmt-1".to_owned(),
                "overview".to_owned()
            ))
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut seen_stamp = use_signal(|| stamp.clone());"));
        assert!(mount.contains("seen_stamp.read().clone() != stamp"));
        assert!(mount.contains("seen_entry.read().clone() == entry"));
        assert!(mount.contains("sales_receipt_text.set(linked_sales_receipt.clone().unwrap_or_default());"));
        assert!(mount.contains("sales_receipt_id.set(linked_sales_receipt.clone());"));
        assert!(mount.contains("sales_tab.set(linked_sales_tab.clone());"));
        assert!(mount.contains("bank_statement_text.set("));
        assert!(mount.contains("bank_statement_id.set(linked_bank_statement.clone().map(|(id, _)| id));"));
        assert!(mount.contains("bank_statement_section\n            .set(linked_bank_statement.clone().map(|(_, section)| section));"));
        let sync_at = mount.find("let mut seen_stamp").expect("stamp sync");
        let effect_at = mount.find("use_effect").expect("route effect");
        let open_at = mount.find("let open_sales_receipt").expect("open receipt");
        let callback_at = mount.find("let sales_receipt_cb").expect("receipt callback");
        assert!(sync_at < effect_at);
        assert!(sync_at < open_at);
        assert!(sync_at < callback_at);
    }

    #[test]
    fn statement_package_state_reset_on_scope_stamp_change() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = detail_stamp(&base, Some("u-1"));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-8",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            assert_ne!(stamp, detail_stamp(&changed, Some("u-1")));
        }
        assert_ne!(stamp, detail_stamp(&base, Some("u-2")));
        assert_ne!(stamp, detail_stamp(&base, None));
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/finance/reports/statement-packages/pkg-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::StatementPackage(
                "pkg-1".to_owned(),
                "overview".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "other",
                Some(
                    "/holdings/acme/finance/reports/statement-packages/pkg-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut seen_stamp = use_signal(|| stamp.clone());"));
        assert!(mount.contains("seen_stamp.read().clone() != stamp"));
        assert!(mount.contains("seen_entry.read().clone() == entry"));
        assert!(mount.contains("Screen::SalesReceipt | Screen::BankStatement | Screen::StatementPackage"));
        assert!(mount.contains("statement_package_text.set("));
        assert!(mount.contains("statement_package_id.set(linked_statement_package.clone().map(|(id, _)| id));"));
        assert!(mount.contains("statement_package_section\n            .set(linked_statement_package.clone().map(|(_, section)| section));"));
        let sync_at = mount.find("let mut seen_stamp").expect("stamp sync");
        let effect_at = mount.find("use_effect").expect("route effect");
        let open_at = mount.find("let open_statement_package").expect("open package");
        let callback_at = mount.find("let statement_package_back_cb").expect("package callback");
        assert!(sync_at < effect_at);
        assert!(sync_at < open_at);
        assert!(sync_at < callback_at);
    }

    fn access_list(valid: bool, company: &str, selected: Option<(&str, i64)>) -> RoleList {
        RoleList {
            options: vec![RoleOption {
                id: "as-1".to_owned(),
                version: 2,
                label: "Manager".to_owned(),
                href: "/holdings/acme/home".to_owned(),
            }],
            revision: if selected.is_some() { 7 } else { 0 },
            selected: selected.map(|(id, _)| id.to_owned()),
            selected_version: selected.map(|(_, version)| version).unwrap_or(0),
            valid,
            company: company.to_owned(),
        }
    }

    fn access_tag() -> AccessTag {
        AccessTag {
            epoch: 3,
            company: "co-acme".to_owned(),
            stamp: "stamp-1".to_owned(),
        }
    }

    fn access_got(result: Result<RoleList, RoleError>) -> Option<Option<AccessResult>> {
        Some(Some(AccessResult {
            tag: access_tag(),
            result,
        }))
    }

    #[test]
    fn sensitive_screens_require_a_live_assignment_gate() {
        assert!(sensitive_screen(Screen::SalesReceipt));
        assert!(sensitive_screen(Screen::BankStatement));
        assert!(sensitive_screen(Screen::StatementPackage));
        assert!(!sensitive_screen(Screen::Home));
        assert!(sensitive_screen(Screen::Reports));
        assert!(!sensitive_screen(Screen::Sales));

        let tag = access_tag();
        let live = access_list(true, "co-acme", Some(("as-1", 2)));
        assert_eq!(
            access_gate(&access_got(Ok(live.clone())), &tag, true),
            AccessGate::Live
        );
        assert_eq!(
            access_gate(&access_got(Ok(live)), &tag, false),
            AccessGate::Live
        );
        assert_eq!(access_gate(&None, &tag, true), AccessGate::Checking);
        assert_eq!(
            access_gate(&Some(None), &tag, true),
            AccessGate::Checking
        );
        assert_eq!(access_gate(&None, &tag, false), AccessGate::Live);

        let revoked = access_list(false, "co-acme", Some(("as-1", 2)));
        assert_eq!(
            access_gate(&access_got(Ok(revoked)), &tag, true),
            AccessGate::Revoked
        );
        let foreign = access_list(true, "co-other", Some(("as-1", 2)));
        assert_eq!(
            access_gate(&access_got(Ok(foreign)), &tag, true),
            AccessGate::Revoked
        );
        let shrunk = access_list(true, "co-acme", Some(("as-9", 1)));
        assert_eq!(
            access_gate(&access_got(Ok(shrunk)), &tag, true),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(
                &access_got(Err(RoleError::Unauthenticated("expired".to_owned()))),
                &tag,
                true,
            ),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(
                &access_got(Err(RoleError::Transport("offline".to_owned()))),
                &tag,
                true,
            ),
            AccessGate::Unavailable
        );
    }

    #[test]
    fn unselected_authorized_deep_link_routes_to_role_choice_without_clearing() {
        let tag = access_tag();
        let unselected = access_list(false, "co-acme", None);
        let got = access_got(Ok(unselected));
        assert_eq!(
            access_gate(&got, &tag, true),
            AccessGate::Unselected
        );
        assert!(!access_clears(&got, &tag, true));
        for screen in [
            Screen::SalesReceipt,
            Screen::BankStatement,
            Screen::StatementPackage,
            Screen::Reports,
        ] {
            assert_eq!(
                access_gate(&got, &tag, sensitive_screen(screen)),
                AccessGate::Unselected,
                "{screen:?}"
            );
        }
        let mut empty = access_list(false, "co-acme", None);
        empty.options.clear();
        assert_eq!(
            access_gate(&access_got(Ok(empty)), &tag, true),
            AccessGate::Revoked
        );
        assert!(access_clears(
            &access_got(Ok(access_list(false, "co-acme", Some(("as-1", 2))))),
            &tag,
            true,
        ));
    }

    #[test]
    fn genuine_first_use_unselected_and_invalid_states_stay_revoked() {
        let tag = access_tag();
        let genuine = access_got(Ok(access_list(false, "co-acme", None)));
        assert_eq!(
            access_gate(&genuine, &tag, sensitive_screen(Screen::Reports)),
            AccessGate::Unselected
        );
        assert!(!access_clears(&genuine, &tag, true));
        let mut expired = access_list(false, "co-acme", None);
        expired.revision = 7;
        assert_eq!(
            access_gate(&access_got(Ok(expired)), &tag, true),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(&access_got(Ok(access_list(true, "co-acme", None))), &tag, true),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(&access_got(Ok(access_list(false, "co-other", None))), &tag, true),
            AccessGate::Revoked
        );
        let mut stamped = access_list(false, "co-acme", None);
        stamped.selected_version = 2;
        assert_eq!(
            access_gate(&access_got(Ok(stamped)), &tag, true),
            AccessGate::Revoked
        );
    }

    #[test]
    fn first_use_reports_target_supports_only_reports_and_explicit_hints() {
        let route = super::reports_route("", "acme").expect("reports route");
        assert_eq!(
            first_use_reports_target("acme", Some(&route), Some("co-acme".to_owned())),
            Some((route.clone(), Some("co-acme".to_owned()), false))
        );
        let escaped = route.replace('/', "%2F");
        assert_eq!(
            first_use_reports_target(
                "acme",
                Some(&format!("/choose-work-role?companyId=co-acme&next={escaped}")),
                None,
            ),
            Some((route.clone(), Some("co-acme".to_owned()), true))
        );
        assert_eq!(
            first_use_reports_target(
                "acme",
                Some(&format!("/launch?companyId=co-acme&next={escaped}")),
                None,
            ),
            Some((route, Some("co-acme".to_owned()), true))
        );
        for raw in [
            "/holdings/acme/home",
            "/holdings/other/finance/reports",
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/holdings/acme/finance/does-not-exist",
        ] {
            assert_eq!(
                first_use_reports_target("acme", Some(raw), None),
                None,
                "unsupported first-use target must fail closed: {raw}"
            );
        }
        assert_eq!(first_use_reports_target("", Some("/holdings/acme/finance/reports"), None), None);
        assert_eq!(first_use_reports_target("acme", None, None), None);
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let first_use_at = mount.find("first_use_reports_target(&stand.slug").expect("first use");
        let sign_in_at = mount.find("Sign in required").expect("sign in fallback");
        assert!(first_use_at < sign_in_at);
        assert!(source.contains("first_use_company_remote(&transport, &base, &slug, &headers, hint.as_deref(), explicit)"));
        assert!(source.contains("first_use_unselected(list, company)"));
    }

    #[test]
    fn reports_direct_landing_routes_unselected_to_role_choice_and_resumes() {
        let route = super::reports_route("", "acme").expect("reports route");
        assert_eq!(
            super::entry_for("acme", Some(route.clone())),
            Entry::Section(Screen::Reports),
            "{route}"
        );
        assert!(sensitive_screen(Screen::Reports));
        let tag = access_tag();
        let unselected = access_got(Ok(access_list(false, "co-acme", None)));
        assert_eq!(
            access_gate(&unselected, &tag, sensitive_screen(Screen::Reports)),
            AccessGate::Unselected
        );
        assert!(!access_clears(&unselected, &tag, sensitive_screen(Screen::Reports)));
        let revoked = access_got(Ok(access_list(false, "co-acme", Some(("as-1", 2)))));
        assert_eq!(
            access_gate(&revoked, &tag, sensitive_screen(Screen::Reports)),
            AccessGate::Revoked
        );
        assert!(access_clears(&revoked, &tag, sensitive_screen(Screen::Reports)));
        assert_eq!(
            access_gate(
                &access_got(Err(RoleError::Unauthenticated("expired".to_owned()))),
                &tag,
                sensitive_screen(Screen::Reports),
            ),
            AccessGate::Revoked
        );
        let live = access_got(Ok(access_list(true, "co-acme", Some(("as-1", 2)))));
        assert_eq!(
            access_gate(&live, &tag, sensitive_screen(Screen::Reports)),
            AccessGate::Live
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("Screen::Reports => match access_now"));
        assert_eq!(mount.matches("next: access_next.clone()").count(), 4);
    }

    #[test]
    fn stale_tagged_access_result_never_applies_gate_or_clearing() {
        let revoked = access_list(false, "co-acme", Some(("as-1", 2)));
        let got = access_got(Ok(revoked));
        for current in [
            AccessTag {
                epoch: 4,
                ..access_tag()
            },
            AccessTag {
                company: "co-other".to_owned(),
                ..access_tag()
            },
            AccessTag {
                stamp: "stamp-2".to_owned(),
                ..access_tag()
            },
        ] {
            assert_eq!(
                access_gate(&got, &current, true),
                AccessGate::Checking,
                "{current:?}"
            );
            assert!(!access_clears(&got, &current, true), "{current:?}");
        }
        let live = access_list(true, "co-acme", Some(("as-1", 2)));
        let got = access_got(Ok(live));
        let switched_stamp = AccessTag {
            stamp: "stamp-2".to_owned(),
            ..access_tag()
        };
        assert_eq!(
            access_gate(&got, &switched_stamp, true),
            AccessGate::Checking
        );
        let switched_company = AccessTag {
            company: "co-other".to_owned(),
            ..access_tag()
        };
        assert_eq!(
            access_gate(&got, &switched_company, true),
            AccessGate::Checking
        );
    }

    #[test]
    fn synthesized_sensitive_routes_stay_sensitive_and_unselected_without_selection() {
        let tag = access_tag();
        let unselected = access_list(false, "co-acme", None);
        for (route, screen, link) in [
            (
                super::sales_receipt_route("", "acme", "rcpt-1"),
                Screen::SalesReceipt,
                Link::SalesReceipt("rcpt-1".to_owned()),
            ),
            (
                super::statement_package_route("", "acme", "pkg-1", "overview"),
                Screen::StatementPackage,
                Link::StatementPackage("pkg-1".to_owned(), "overview".to_owned()),
            ),
        ] {
            let route = route.expect("synthesized sensitive route");
            assert_eq!(
                super::entry_for("acme", Some(route.clone())),
                Entry::Link(link),
                "{route}"
            );
            assert!(sensitive_screen(screen), "{route}");
            assert_eq!(
                access_gate(&access_got(Ok(unselected.clone())), &tag, sensitive_screen(screen)),
                AccessGate::Unselected,
                "{route}"
            );
            assert!(!access_clears(
                &access_got(Ok(unselected.clone())),
                &tag,
                sensitive_screen(screen),
            ));
        }
        let source = include_str!("finance.rs");
        assert!(source.contains("sales_receipt_route(\"\", slug, &id)"));
        assert!(source.contains("statement_package_route(\"\", slug, &id, &section)"));
    }

    #[test]
    fn sensitive_screens_revalidate_assignment_and_clear_on_revocation() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let mut access_epoch = use_signal(|| 0u64);"));
        assert!(mount.contains("seen_access_stamp.read().clone() != stamp"));
        assert!(mount.contains("*seen_access_route.read() != route_tick"));
        assert!(mount.contains("let access_resource = use_resource(move || {"));
        assert!(mount.contains("Some(p) => Some(AccessResult {"));
        assert!(mount.contains("epoch: *access_tick.read(),"));
        assert!(mount.contains("company: access_fetch_company.clone(),"));
        assert!(mount.contains("stamp: access_stamp.clone(),"));
        let flat: String = mount.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(flat.contains("access_gate(&access_got,&access_tag_now,"));
        assert!(mount.contains("company: access_company.clone(),"));
        assert!(mount.contains("if access_clears("));
        assert!(mount.contains("clear_sales_receipt_id.set(None);"));
        assert!(mount.contains("clear_bank_statement_id.set(None);"));
        assert!(mount.contains("clear_statement_package_id.set(None);"));
        assert_eq!(mount.matches("AccessGate::Revoked => rsx! {").count(), 4);
        assert_eq!(mount.matches("AccessGate::Checking => rsx! {").count(), 4);
        assert_eq!(mount.matches("AccessGate::Unavailable => rsx! {").count(), 4);
        assert_eq!(mount.matches("AccessGate::Unselected => rsx! {").count(), 4);
        assert_eq!(
            mount.matches("RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone()").count(),
            4
        );
        assert_eq!(mount.matches("SalesReceiptView { port: view.clone()").count(), 1);
        assert_eq!(mount.matches("BankStatementView { port: view.clone()").count(), 1);
        assert_eq!(mount.matches("StatementPackageView { port: view.clone()").count(), 1);
        assert!(source.contains("selected_still_valid(list, company)"));
        assert!(source.contains("RoleError::Unauthenticated(_)"));
    }

    struct Offline(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl erpx_client::Transport for Offline {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }

        fn patch(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SharedProps {
        port: Port,
        slug: String,
    }

    fn shared_root(props: SharedProps) -> Element {
        rsx! {
            AppView { port: props.port, slug: props.slug }
        }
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

    fn render_shared(port: Port, slug: &str) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(
            shared_root,
            SharedProps {
                port,
                slug: slug.to_owned(),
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
    fn shared_finance_app_route_renders_isolated_for_a_second_window() {
        let windows = [
            (
                "acme",
                erpx_client::Context::new(
                    "co-acme",
                    "as-7",
                    4,
                    2,
                    Some("main".to_owned()),
                    Some("ops".to_owned()),
                )
                .expect("context"),
                "u-1",
            ),
            (
                "northstar",
                erpx_client::Context::new(
                    "co-northstar",
                    "as-3",
                    1,
                    1,
                    Some("east".to_owned()),
                    Some("sales".to_owned()),
                )
                .expect("context"),
                "u-2",
            ),
        ];
        let mut stamps = Vec::new();
        for (slug, context, user) in windows {
            let urls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let http = erpx_finance_product_ui::HttpFinancePort::new(
                "http://127.0.0.1:3100",
                slug,
                Vec::new(),
                Offline(urls.clone()),
            )
            .with_context(context.clone())
            .with_context_user(user);
            let port: std::sync::Arc<dyn FinancePort> = std::sync::Arc::new(http);
            let texts = render_shared(Port(port), slug);
            assert!(
                texts.iter().any(|text| text.contains("fx-fin-tab-0")),
                "shared FinanceApp tab ids missing for {slug}"
            );
            assert!(
                !texts.iter().any(|text| text.contains("fx-fin-launcher-tab-0")),
                "launcher tab ids leaked into the shared route for {slug}"
            );
            assert!(
                texts.iter().any(|text| text.contains("Bank reconciliation")),
                "shared FinanceApp sections missing for {slug}"
            );
            let seen = urls.lock().expect("urls lock");
            assert!(!seen.is_empty(), "shared route made no request for {slug}");
            let scoped = format!("/holdings/{slug}/");
            assert!(
                seen.iter().all(|url| url.contains(&scoped)),
                "{slug} window leaked across workspaces: {seen:?}"
            );
            stamps.push(detail_stamp(&context, Some(user)));
        }
        assert_ne!(stamps[0], stamps[1]);
        assert_ne!(
            detail_key("invoice", "inv-1", &stamps[0]),
            detail_key("invoice", "inv-1", &stamps[1])
        );
    }

    #[test]
    fn expense_return_defaults_to_my_work_tracking() {
        let base = "/holdings/acme/finance/documents/expenses/new";
        for raw in [
            base.to_owned(),
            format!("{base}?return="),
            format!("{base}?other=view%3Dactions"),
            format!("{base}?return=view%3Dactions&return=view%3Dtracking"),
            format!("{base}?return=%zz"),
            format!("{base}?return=view%3Dhas%20space%26offset%3D-1"),
            format!("{base}?return=offset%3D9999999999"),
            format!("{base}?return=q%3D{}", "x".repeat(129)),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Section(Screen::NewExpense),
                "{raw}"
            );
            let href = expense_ret_href(&raw, "acme").expect("safe default href");
            assert_eq!(href, format!("/holdings/acme/work?{RET_DEFAULT}"), "{raw}");
            assert!(erpx_ui::safe_nav_href(&href), "{raw}");
        }
        assert_eq!(ret_filters(""), RET_DEFAULT);
        assert_eq!(
            ret_filters("view=tracking&tracking=requests"),
            "view=tracking&tracking=requests"
        );
        assert_eq!(pct_decode("%zz"), None);
        assert_eq!(pct_decode("a+b%20c").as_deref(), Some("a b c"));
    }

    #[test]
    fn expense_return_keeps_only_allowlisted_filters() {
        let raw = "/holdings/acme/finance/documents/expenses/new?return=view%3Dtracking%26tracking%3Drequests%26type%3Dexpense";
        assert_eq!(
            expense_ret_href(raw, "acme").as_deref(),
            Some("/holdings/acme/work?view=tracking&tracking=requests&type=expense")
        );
        let raw = "/holdings/acme/finance/documents/expenses/new?return=view%3Dactions%26token%3Dabc%26offset%3D20%26q%3DHarbor%20Ltd%26return%3Dhttps%3A%2F%2Fevil.example";
        let href = expense_ret_href(raw, "acme").expect("stripped href");
        assert_eq!(href, "/holdings/acme/work?view=actions&offset=20&q=Harbor+Ltd");
        assert!(!href.contains("token") && !href.contains("evil"));
        assert_eq!(
            ret_filters("q=one&q=two&queue=mine&bogus=x&view=waiting"),
            "q=one&queue=mine&view=waiting"
        );
    }

    #[test]
    fn expense_return_rejects_external_and_foreign_urls() {
        let base = "/holdings/acme/finance/documents/expenses/new";
        for evil in [
            "https%3A%2F%2Fevil.example%2Fx",
            "%2F%2Fevil.example%2Fx",
            "%2F%5Cevil.example",
            "%2Fholdings%2Fother%2Fwork%3Fview%3Dactions",
            "view%3Dtracking%00",
            "%5C%5Cevil.example",
        ] {
            let raw = format!("{base}?return={evil}");
            let href = expense_ret_href(&raw, "acme").expect("safe default href");
            assert_eq!(href, format!("/holdings/acme/work?{RET_DEFAULT}"), "{evil}");
            assert!(!href.contains("evil"), "{evil}");
        }
        assert_eq!(
            expense_ret_href("/holdings/other/finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/finance/other/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/finance/acme/today?return=view%3Dactions", "acme"),
            None
        );
        assert_eq!(expense_ret_href("/holdings/acme/finance/documents/expenses/new", ""), None);
    }

    #[test]
    fn expense_return_preserves_branch_and_department_scope() {
        let suffix = "?return=view%3Dtracking%26type%3Dexpense";
        for (raw, href) in [
            (
                format!("/holdings/acme/branches/bangkok/finance/documents/expenses/new{suffix}"),
                "/holdings/acme/branches/bangkok/work?view=tracking&type=expense",
            ),
            (
                format!("/holdings/acme/departments/sales/finance/documents/expenses/new{suffix}"),
                "/holdings/acme/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!(
                    "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new{suffix}"
                ),
                "/holdings/acme/branches/bangkok/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!("/holdings/acme/@record/finance/documents/expenses/new{suffix}"),
                "/holdings/acme/work?view=tracking&type=expense",
            ),
            (
                format!(
                    "/holdings/acme/branches/bangkok/@record/finance/documents/expenses/new{suffix}"
                ),
                "/holdings/acme/branches/bangkok/work?view=tracking&type=expense",
            ),
            (
                format!(
                    "/holdings/acme/departments/sales/@record/finance/documents/expenses/new{suffix}"
                ),
                "/holdings/acme/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!(
                    "/holdings/acme/branches/bangkok/departments/sales/@record/finance/documents/expenses/new{suffix}"
                ),
                "/holdings/acme/branches/bangkok/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!("/finance/acme/documents/expenses/new{suffix}"),
                "/holdings/acme/work?view=tracking&type=expense",
            ),
        ] {
            assert_eq!(expense_ret_href(&raw, "acme").as_deref(), Some(href), "{raw}");
        }
        assert_eq!(
            expense_ret_href("/holdings/acme/branches/../finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/acme/branches//finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/other/branches/bangkok/finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/acme/@record/@record/finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/acme/branches/../@record/finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/other/@record/finance/documents/expenses/new", "acme"),
            None
        );
    }

    #[test]
    fn expense_return_link_renders_after_gate_only_on_new_expense() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("let Gate::Open(context) = opened else").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let ret_at = mount.find("expense_ret_href(&raw, &slug)").expect("return href");
        let screen_at = mount.find("Screen::NewExpense =>").expect("expense screen");
        assert!(gate_at < entry_at && entry_at < ret_at && ret_at < screen_at);
        assert!(mount.contains("a { class: \"fin-btn fin-btn-ghost\", href: \"{href}\""));
        assert!(mount.contains("My work"));
        assert!(mount.contains("NewExpenseView { port: view.clone(), slug: slug.clone() }"));
        assert!(!mount.contains("href: \"{raw}\""));
    }

    #[test]
    fn section_links_open_home_new_journal_and_refunds() {
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        for (raw, screen) in [
            ("/finance/acme/home", Screen::Home),
            ("/finance/acme/new-journal", Screen::NewJournal),
            ("/finance/acme/refunds", Screen::Refunds),
        ] {
            let entry = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(entry, Entry::Section(screen), "{raw}");
            let from = if screen == Screen::Home {
                Entry::Section(Screen::Bank)
            } else {
                nav.clone()
            };
            assert_eq!(follow(&from, &entry), Some((screen, None)), "{raw}");
        }
        for raw in [
            "/finance/other/home",
            "/finance/other/new-journal",
            "/finance/other/refunds",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn scoped_holdings_links_open_records_and_setup_policy_in_matching_workspace() {
        let bucket = Entry::Link(Link::AgingBucket(
            "bucket-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/branches/bangkok/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/aging_bucket/bucket-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/acme/@record/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/aging_bucket/bucket-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                bucket,
                "{raw}"
            );
        }
        let report_row = Entry::Link(Link::FinanceReportRow(
            "row-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_report_row/row-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_report_row/row-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                report_row,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_report/assets/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_report/assets",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_report/assets/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_report/assets/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_report/assets/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(Screen::Reports),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/branches/bangkok/finance/setup/policy",
            "/holdings/acme/departments/sales/finance/setup/policy?chart=chart-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/setup/policy",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Section(Screen::Setup),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/branches/bangkok/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/acme/branches//finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/other/departments/sales/finance/accounting/records/finance_report/assets/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_report/assets/overview",
            "/holdings/other/branches/bangkok/finance/setup/policy",
            "/holdings/acme/branches/bangkok/finance/setup/policy/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/branches/bangkok/finance/setup/policy".to_owned())
                )
            ),
            Some((Screen::Setup, None))
        );
    }
}
