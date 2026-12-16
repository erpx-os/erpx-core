//! Consolidated classifier for the finance catch-all contract
//! (`/api/v1/holdings/{holdingSlug}/finance/{...path}`, GET + POST).
//!
//! Mirrors, branch for branch and in the retained order, the TS handler
//! `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts`.
//! Transport facts only (decoded segments, presence of a query, the
//! `projectId`/`kind` selectors): no session, actor, Company scope,
//! permission, body parsing or SQL lives here. Composition resolves the
//! WorkContext (except where `requires_actor_before_dispatch` is false)
//! and binds each action to its owner implementation; the retained
//! per-family Zod schemas stay with those implementations.
//!
//! Dispositions encode deletion readiness per branch:
//! - `NativePinned`: an exact gateway pin already owns the public path;
//!   the consolidated router must fail closed (404, or the retained 410
//!   for `expenses`) when reached.
//! - `RustWorkspace`: a Rust owner read (or, for revenue recognition, the
//!   Rust command router) already executes the branch; composition
//!   mounts/binds it and adds the gateway pin.
//! - `NativeTransport`: the retained TS arm is a fail-closed transport
//!   to a composition-mounted native service; composition binds the
//!   transport target directly and adds the pin.
//! - `TsOnly`: the branch still executes TS (`@erpx/finance-server/*`
//!   services/adapters); not deletion-ready until ported owner-side.
//! - `CrossOwner`: the executing logic belongs to another owner
//!   (Projects cost allocations, Commerce expense-setup mapping,
//!   Procurement supplier batches).
//! - `Provider`: the branch needs an external runtime/provider fact
//!   (finance-ai queue env/resources, CSV/HTML export streams with
//!   SHA-256 headers) beyond owner SQL parity.

/// One retained error fact: HTTP status, stable code, exact message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatchAllError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}

fn err(status: u16, code: &'static str, message: &str) -> CatchAllError {
    CatchAllError {
        status,
        code,
        message: message.to_owned(),
    }
}

/// Fallthrough 404 of the retained handler (GET and POST tails).
pub fn not_found() -> CatchAllError {
    err(404, "NOT_FOUND", "Finance resource not found.")
}

/// `POST` origin gate (handler line 257): runs before every branch.
pub fn origin_forbidden() -> CatchAllError {
    err(403, "ORIGIN_FORBIDDEN", "Use the application origin.")
}

/// `needCommand` gate of the retained TS POST branches.
pub fn idempotency_key_required() -> CatchAllError {
    err(
        422,
        "IDEMPOTENCY_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
}

fn native_unavailable(message: &str) -> CatchAllError {
    err(503, "NATIVE_FINANCE_UNAVAILABLE", message)
}

/// Deletion-readiness class of one classified branch (see module doc).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Disposition {
    NativePinned,
    RustWorkspace,
    NativeTransport,
    TsOnly,
    CrossOwner,
    Provider,
}

/// Query facts the retained GET handler branches on. Other selectors
/// (`chartId`, cursors, dates) are workspace-owned and pass through.
#[derive(Clone, Copy, Debug, Default)]
pub struct GetQuery {
    /// Any query key at all (the expense-setup arm rejects every key).
    pub has_any: bool,
    pub project_id: Option<&'static str>,
    pub kind: Option<&'static str>,
}

/// Every branch of the retained handler, in handler order. Ids are the
/// decoded `{id}` segment; sub-actions are the validated literal
/// segment (`approve`, `post`, ...), mirroring the handler's checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    // GET journal workspaces (before any actor resolution).
    JournalEditWorkspace {
        id: String,
    },
    JournalCreateWorkspace {
        id: String,
    },
    JournalReverseWorkspace {
        id: String,
    },
    JournalWorkspace {
        id: String,
    },
    // GET workspaces and reads.
    BankWorkspace,
    ExpenseSetupWorkspace,
    DueDraftWorkspace,
    GroupEditionWorkspace,
    GroupEditionExport {
        id: String,
    },
    InstrumentWorkspace,
    AssetPolicyWorkspace,
    BookAdjustmentWorkspace,
    BusinessContractWorkspace,
    CompanyToolsList,
    BankMatchGroupWorkspace,
    CollectionWorkspace,
    CashForecast,
    BookMappingWorkspace,
    PlanningWorkspace,
    BudgetActuals {
        id: String,
    },
    ReportSnapshotExport {
        id: String,
    },
    ReportingWorkspace,
    StatementPackageDetail {
        id: String,
    },
    StatementPackageExport {
        id: String,
    },
    AssetPage,
    AssetDetail {
        id: String,
    },
    AiWorkspace,
    AccountingProfiles,
    FinancialEvents,
    TaxIdentityWorkspace,
    WithholdingMonthWorkspace,
    WithholdingMonthExport {
        id: String,
    },
    WithholdingWorkspace,
    ThaiDocumentDetail {
        id: String,
    },
    ThaiDocumentExport {
        id: String,
    },
    TaxRegisterWorkspace,
    TaxEntryDetail {
        id: String,
    },
    VatCorrectionDetail {
        id: String,
    },
    VatPackageDetail {
        id: String,
    },
    VatPackageExport {
        id: String,
    },
    ChartList,
    ChartAccountsGone,
    SupplierBatchExportRecovery {
        id: String,
    },
    SupplierBatches {
        request_id: Option<String>,
    },
    RefundInstructionExportRecover {
        id: String,
    },
    Refunds {
        request_id: Option<String>,
    },
    PeriodWorkspace {
        id: String,
    },
    PeriodList,
    ProjectCostAllocations,
    ServiceInvoiceReadback {
        id: String,
    },
    InvoicesGone,
    SupplierBillDetail {
        id: String,
    },
    ServicePaymentReadback {
        id: String,
    },
    PaymentsGone,
    TrialBalanceGone,
    StatementsGone,
    Aging {
        kind: &'static str,
    },
    EngineWorkspace,
    IntercompanyWorkspace,
    GroupEntityWorkspace,
    ConsolidationRunWorkspace,
    AccrualSchedulePage,
    CalculationRunDetail {
        id: String,
    },
    // POST native-transport-first branches (before actor resolution).
    InvoicePost {
        id: String,
    },
    InvoiceConfirmNoCharge {
        id: String,
    },
    InvoiceEdit {
        id: String,
    },
    InvoiceVoid {
        id: String,
    },
    PeriodCloseAction {
        id: String,
        action: &'static str,
    },
    RevenueRecognize {
        id: String,
    },
    DueDraftCreate,
    DueDraftDecide {
        id: String,
        action: &'static str,
    },
    OpeningBalance {
        step: &'static str,
    },
    // POST native-transport branches (after actor resolution).
    BankStatementsImport,
    BankGenericImport,
    BankTransactionReconcile {
        id: String,
    },
    BankOther,
    ServicePaymentAction {
        id: String,
        action: &'static str,
    },
    PeriodCreate,
    // POST TS-executed branches.
    ExpenseSetupCommand {
        step: &'static str,
    },
    ZeroUsageBillDecide {
        id: String,
        action: &'static str,
    },
    InstrumentPrepare,
    InstrumentDecide {
        id: String,
        action: &'static str,
    },
    InstrumentRunPrepare {
        id: String,
    },
    InstrumentRunDecide {
        id: String,
        action: &'static str,
    },
    InstrumentRunReverse {
        id: String,
    },
    AssetPolicyPrepare,
    AssetPolicyDecide {
        id: String,
        action: &'static str,
    },
    AssetPolicyRunPrepare {
        id: String,
    },
    AssetPolicyRunDecide {
        id: String,
        action: &'static str,
    },
    AssetPolicyRunReverse {
        id: String,
    },
    BookAdjustmentPrepare,
    BookAdjustmentDecide {
        id: String,
        action: &'static str,
    },
    BookAdjustmentReverse {
        id: String,
    },
    BusinessContractPrepare,
    BusinessContractDecide {
        id: String,
        action: &'static str,
    },
    BusinessContractBill {
        id: String,
    },
    BillingCorrectionPrepare {
        id: String,
    },
    BillingCorrectionDecide {
        id: String,
        action: &'static str,
    },
    BusinessBillRevision {
        id: String,
    },
    RecognitionPrepare,
    RecognitionDecide {
        id: String,
        action: &'static str,
    },
    RecognitionReverse {
        id: String,
    },
    CompanyToolSet,
    GroupEditionPrepare,
    GroupEditionDecide {
        id: String,
        action: &'static str,
    },
    OwnershipEditionPrepare,
    OwnershipEditionDecide {
        id: String,
        action: &'static str,
    },
    AcquisitionEditionPrepare,
    AcquisitionEditionDecide {
        id: String,
        action: &'static str,
    },
    IntercompanyPairPrepare,
    IntercompanyPairDecide {
        id: String,
        action: &'static str,
    },
    BankCsvMappingCreate,
    BankCsvImportCreate,
    BankMatchGroupPropose,
    BankMatchGroupDecide {
        id: String,
        action: &'static str,
    },
    CollectionCasePrepare,
    CollectionCaseRevise {
        id: String,
    },
    CollectionCaseDecide {
        id: String,
        action: &'static str,
    },
    BudgetRevisionPrepare,
    BudgetImportCsv,
    ForecastPrepare,
    ReportDefinitionPrepare,
    PlanDecide {
        family: &'static str,
        id: String,
        action: &'static str,
    },
    ReportSnapshot {
        id: String,
    },
    DimensionCreate,
    BookRulePrepare,
    BookRuleDecide {
        id: String,
        action: &'static str,
    },
    TaxIdentityPrepare,
    TaxIdentityEdit {
        id: String,
    },
    TaxIdentityDecide {
        id: String,
    },
    WithholdingPackagePrepare,
    WithholdingPackageDecide {
        id: String,
    },
    WithholdingRemit {
        id: String,
    },
    WithholdingRemittanceReverse {
        id: String,
    },
    WithholdingAssessmentDecide {
        id: String,
    },
    ThaiInvoiceIssue {
        id: String,
    },
    ThaiDocumentChangePrepare {
        id: String,
    },
    ThaiDocumentChangeDecide {
        id: String,
    },
    StatementPackagePrepare,
    StatementPackageDecide {
        id: String,
        action: &'static str,
    },
    YearClosingPrepare,
    YearClosingDecide {
        id: String,
        action: &'static str,
    },
    AiPolicySave,
    AiPrepare,
    AiDismiss {
        id: String,
    },
    AiApplyDraft {
        id: String,
    },
    AccountingProfilePrepare,
    AccountingProfileDecide {
        id: String,
        action: &'static str,
    },
    VatEntryPrepare,
    VatCorrectionPrepare {
        id: String,
    },
    VatCorrectionReview {
        id: String,
        action: &'static str,
    },
    VatEntryReview {
        id: String,
        action: &'static str,
    },
    VatPackagePrepare,
    VatPackageApprove {
        id: String,
    },
    VatPackageExportWorkpaper {
        id: String,
    },
    VatPackageFile {
        id: String,
    },
    VatPackageSupersede {
        id: String,
    },
    ProjectCostCreate,
    ProjectCostReview {
        id: String,
    },
    CalculationRunCreate,
    CalculationRunDecide {
        id: String,
        action: &'static str,
    },
    IntercompanyCreate,
    IntercompanyDecide {
        id: String,
        action: &'static str,
    },
    GroupEntityCreate,
    ConsolidationEliminationCreate {
        id: String,
    },
    ConsolidationEliminationDecide {
        id: String,
        action: &'static str,
    },
    ConsolidationRunCreate,
    ConsolidationRunDecide {
        id: String,
        action: &'static str,
    },
    AccrualScheduleCreate,
    AccrualScheduleDecide {
        id: String,
        action: &'static str,
    },
    AccrualRunPrepare {
        id: String,
    },
    AccrualRunPost {
        id: String,
    },
    FxRevaluationPrepare,
    FxRevaluationDecide {
        id: String,
        action: &'static str,
    },
    PeriodCloseChecks {
        id: String,
    },
    SupplierBatchCreate,
    SupplierBatchDecide {
        id: String,
        action: &'static str,
    },
    SupplierBatchExport {
        id: String,
    },
    SupplierInstructionResult {
        id: String,
    },
    SupplierInstructionConfirm {
        id: String,
    },
    RefundApprove {
        id: String,
    },
    RefundInstructionPrepare {
        id: String,
    },
    RefundInstructionsExport,
    RefundBankEvidence {
        id: String,
    },
    RefundInstructionConfirm {
        id: String,
    },
    RefundInstructionException {
        id: String,
    },
    FinanceStarterCreate,
    PartyCreate,
    InvoiceCreate,
    PaymentCreate,
    PaymentExportReleased,
    TaxCodeCreate,
    AssetCreate,
    AssetEdit {
        id: String,
    },
    AssetCancel {
        id: String,
    },
    AssetActivate {
        id: String,
    },
    AssetDepreciate {
        id: String,
    },
    AssetDisposalPrepare {
        id: String,
    },
    AssetDisposalDecide {
        id: String,
        action: &'static str,
    },
    BudgetCreate,
    ExpensesMoved,
    LeaseCreate,
    LoanCreate,
    RevenueContractCreate,
    RevenueObligationCreate,
}

/// Classification result: the matched branch plus its disposition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Classification {
    pub action: Action,
    pub disposition: Disposition,
}

fn classified(action: Action, disposition: Disposition) -> Classification {
    Classification {
        action,
        disposition,
    }
}

fn id(segments: &[&str], index: usize) -> String {
    segments[index].to_owned()
}

fn opt_id(segments: &[&str], index: usize) -> Option<String> {
    segments.get(index).map(|s| (*s).to_owned())
}

/// Literal sub-action segment, admitted only when in `allowed`.
fn sub_action<'a>(segments: &[&str], index: usize, allowed: &[&'a str]) -> Option<&'a str> {
    let raw = segments.get(index)?;
    allowed.iter().find(|a| **a == *raw).copied()
}

const DUE: Disposition = Disposition::TsOnly;
const PINNED: Disposition = Disposition::NativePinned;
const RUST: Disposition = Disposition::RustWorkspace;
const TRANSPORT: Disposition = Disposition::NativeTransport;
const CROSS: Disposition = Disposition::CrossOwner;
const PROVIDER: Disposition = Disposition::Provider;

/// Classify one GET branch in retained-handler order (lines 129-250).
/// The four journal-workspace arms run before actor resolution; the
/// caller must not pre-gate them (see application `requires_actor`).
pub fn classify_get(segments: &[&str], query: GetQuery) -> Result<Classification, CatchAllError> {
    let n = segments.len();
    let s0 = segments.first().copied().unwrap_or_default();
    if n == 3 && s0 == "journals" {
        match segments[2] {
            "edit-workspace" => {
                return Ok(classified(
                    Action::JournalEditWorkspace {
                        id: id(segments, 1),
                    },
                    TRANSPORT,
                ));
            }
            "create-workspace" => {
                return Ok(classified(
                    Action::JournalCreateWorkspace {
                        id: id(segments, 1),
                    },
                    TRANSPORT,
                ));
            }
            "reversal-workspace" => {
                return Ok(classified(
                    Action::JournalReverseWorkspace {
                        id: id(segments, 1),
                    },
                    TRANSPORT,
                ));
            }
            "workspace" => {
                return Ok(classified(
                    Action::JournalWorkspace {
                        id: id(segments, 1),
                    },
                    PINNED,
                ));
            }
            _ => {}
        }
    }
    if n == 1 && s0 == "bank" {
        return Ok(classified(Action::BankWorkspace, PINNED));
    }
    if s0.starts_with("expense-setup") {
        if s0 != "expense-setup" || n != 1 {
            return Err(err(404, "NOT_FOUND", "Expense setup resource not found."));
        }
        if query.has_any {
            return Err(err(
                422,
                "VALIDATION_FAILED",
                "Expense setup uses the current Company without a query selector.",
            ));
        }
        return Ok(classified(Action::ExpenseSetupWorkspace, CROSS));
    }
    match s0 {
        "due-drafts" if n == 1 => return Ok(classified(Action::DueDraftWorkspace, PINNED)),
        "group-editions" if n == 1 => return Ok(classified(Action::GroupEditionWorkspace, RUST)),
        "group-editions" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::GroupEditionExport {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        "instruments" if n == 1 => return Ok(classified(Action::InstrumentWorkspace, PINNED)),
        "asset-policies" if n == 1 => return Ok(classified(Action::AssetPolicyWorkspace, PINNED)),
        "book-adjustments" if n == 1 => {
            return Ok(classified(Action::BookAdjustmentWorkspace, PINNED));
        }
        "business-contracts" if n == 1 => {
            return Ok(classified(Action::BusinessContractWorkspace, PINNED));
        }
        "company-tools" if n == 1 => return Ok(classified(Action::CompanyToolsList, PINNED)),
        "bank-match-groups" if n == 1 => {
            return Ok(classified(Action::BankMatchGroupWorkspace, RUST));
        }
        "collection-cases" if n == 1 => return Ok(classified(Action::CollectionWorkspace, RUST)),
        "cash-forecast" if n == 1 => return Ok(classified(Action::CashForecast, RUST)),
        "book-mappings" if n == 1 => return Ok(classified(Action::BookMappingWorkspace, PINNED)),
        "planning" if n == 1 => return Ok(classified(Action::PlanningWorkspace, RUST)),
        "budget-revisions" if n == 3 && segments[2] == "actuals" => {
            return Ok(classified(
                Action::BudgetActuals {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "report-snapshots" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::ReportSnapshotExport {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        "statement-packages" | "year-closings" if n == 1 => {
            return Ok(classified(Action::ReportingWorkspace, RUST));
        }
        "statement-packages" if n == 2 => {
            return Ok(classified(
                Action::StatementPackageDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "statement-packages" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::StatementPackageExport {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        "assets" if n == 1 => return Ok(classified(Action::AssetPage, RUST)),
        "assets" if n == 2 => {
            return Ok(classified(
                Action::AssetDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "ai" if n == 1 => return Ok(classified(Action::AiWorkspace, PROVIDER)),
        "accounting-profiles" => return Ok(classified(Action::AccountingProfiles, if n == 1 { PINNED } else { RUST })),
        "financial-events" => return Ok(classified(Action::FinancialEvents, if n == 1 { PINNED } else { RUST })),
        "tax-identities" if n == 1 => return Ok(classified(Action::TaxIdentityWorkspace, RUST)),
        "withholding-months" if n == 1 => {
            return Ok(classified(Action::WithholdingMonthWorkspace, RUST));
        }
        "withholding-months" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::WithholdingMonthExport {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "withholding" if n == 1 => return Ok(classified(Action::WithholdingWorkspace, RUST)),
        "thai-documents" if n == 2 => {
            return Ok(classified(
                Action::ThaiDocumentDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "thai-documents" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::ThaiDocumentExport {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        "tax-register" if n == 1 => return Ok(classified(Action::TaxRegisterWorkspace, RUST)),
        "tax-entries" if n == 2 => {
            return Ok(classified(
                Action::TaxEntryDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "vat-corrections" if n == 2 => {
            return Ok(classified(
                Action::VatCorrectionDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "vat-packages" if n == 2 => {
            return Ok(classified(
                Action::VatPackageDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "vat-packages" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::VatPackageExport {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        "charts" => {
            if segments.get(1).is_some() && segments.get(2) == Some(&"accounts") {
                return Ok(classified(Action::ChartAccountsGone, PINNED));
            }
            return Ok(classified(Action::ChartList, RUST));
        }
        "supplier-batches" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::SupplierBatchExportRecovery {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
        "supplier-batches" => {
            return Ok(classified(
                Action::SupplierBatches {
                    request_id: opt_id(segments, 1),
                },
                CROSS,
            ));
        }
        "refund-instructions" if n == 3 && segments[2] == "export" => {
            return Ok(classified(
                Action::RefundInstructionExportRecover {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        "refunds" => {
            return Ok(classified(
                Action::Refunds {
                    request_id: opt_id(segments, 1),
                },
                RUST,
            ));
        }
        "periods" if n == 3 && segments[2] == "workspace" => {
            return Ok(classified(
                Action::PeriodWorkspace {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
        "periods" => return Ok(classified(Action::PeriodList, RUST)),
        "project-cost-allocations" => {
            if query.project_id.is_none() {
                return Err(err(
                    422,
                    "PROJECT_ID_REQUIRED",
                    "Select a project for project cost allocations.",
                ));
            }
            return Ok(classified(Action::ProjectCostAllocations, CROSS));
        }
        "invoices" => {
            return Ok(if segments.get(1).is_some() {
                classified(
                    Action::ServiceInvoiceReadback {
                        id: id(segments, 1),
                    },
                    if n == 3 && segments[2] == "workspace" {
                        PINNED
                    } else {
                        TRANSPORT
                    },
                )
            } else {
                classified(Action::InvoicesGone, PINNED)
            });
        }
        "payables" if n == 2 => {
            return Ok(classified(
                Action::SupplierBillDetail {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
        "payments" => {
            return Ok(if segments.get(1).is_some() {
                classified(
                    Action::ServicePaymentReadback {
                        id: id(segments, 1),
                    },
                    if n == 3 && segments[2] == "workspace" {
                        PINNED
                    } else {
                        TRANSPORT
                    },
                )
            } else {
                classified(Action::PaymentsGone, PINNED)
            });
        }
        "trial-balance" => return Ok(classified(Action::TrialBalanceGone, PINNED)),
        "statements" => return Ok(classified(Action::StatementsGone, PINNED)),
        "aging" => {
            let kind = match query.kind {
                Some(k @ ("payable" | "receivable")) => k,
                _ => {
                    return Err(err(
                        422,
                        "INVALID_AGING_KIND",
                        "kind must be payable or receivable.",
                    ));
                }
            };
            return Ok(classified(Action::Aging { kind }, RUST));
        }
        "engines" => return Ok(classified(Action::EngineWorkspace, if n == 1 { PINNED } else { RUST })),
        "intercompany" => return Ok(classified(Action::IntercompanyWorkspace, RUST)),
        "group-entities" => return Ok(classified(Action::GroupEntityWorkspace, RUST)),
        "consolidation-runs" => return Ok(classified(Action::ConsolidationRunWorkspace, RUST)),
        "accrual-schedules" => return Ok(classified(Action::AccrualSchedulePage, RUST)),
        "calculation-runs" if segments.get(1).is_some() => {
            return Ok(classified(
                Action::CalculationRunDetail {
                    id: id(segments, 1),
                },
                RUST,
            ));
        }
        _ => {}
    }
    Err(not_found())
}

/// Classify one POST branch in retained-handler order (lines 261-455).
/// The origin gate (line 257) runs before this in the application
/// layer. Body-schema validation stays with each family implementation;
/// only segment shape is classified here. Transport-first arms
/// (invoices, period close, revenue recognition, due drafts) run
/// before actor resolution in the retained handler.
pub fn classify_post(segments: &[&str]) -> Result<Classification, CatchAllError> {
    let n = segments.len();
    let s0 = segments.first().copied().unwrap_or_default();
    let s2 = segments.get(2).copied();
    // Transport-first arms (lines 261-297).
    if s0 == "invoices" && n == 3 {
        match segments[2] {
            "post" => {
                return Ok(classified(
                    Action::InvoicePost {
                        id: id(segments, 1),
                    },
                    PINNED,
                ));
            }
            "confirm-no-charge" => {
                return Ok(classified(
                    Action::InvoiceConfirmNoCharge {
                        id: id(segments, 1),
                    },
                    PINNED,
                ));
            }
            "void" => {
                return Ok(classified(
                    Action::InvoiceVoid {
                        id: id(segments, 1),
                    },
                    PINNED,
                ));
            }
            _ => {}
        }
    }
    if s0 == "invoices" && n == 2 {
        return Ok(classified(
            Action::InvoiceEdit {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "periods" && n == 3 {
        if let Some(a) = sub_action(
            segments,
            2,
            &["begin-close", "cancel-close", "close", "reopen"],
        ) {
            return Ok(classified(
                Action::PeriodCloseAction {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "revenue-obligations" && n == 3 && segments[2] == "recognize" {
        return Ok(classified(
            Action::RevenueRecognize {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "due-drafts" && n == 1 {
        return Ok(classified(Action::DueDraftCreate, PINNED));
    }
    if s0 == "due-drafts" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["retry", "cancel"]) {
            return Ok(classified(
                Action::DueDraftDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    // After actor resolution: opening balances (line 299; second
    // segment only, any further segments ignored by the retained arm).
    if s0 == "opening-balances" {
        if let Some(step) = sub_action(segments, 1, &["preview", "import"]) {
            return Ok(classified(Action::OpeningBalance { step }, PINNED));
        }
    }
    // Bank native command (line 307): the whole `bank` family is
    // offered to the transport first; import/reconcile misses are 503,
    // every other miss falls through to the TS tail (404).
    if s0 == "bank" {
        if segments.get(1) == Some(&"statements") && segments.get(2) == Some(&"import") {
            return Ok(classified(Action::BankStatementsImport, PINNED));
        }
        if n == 3 && segments[1] == "statements" && segments[2] == "generic-import" {
            return Ok(classified(Action::BankGenericImport, PINNED));
        }
        if n == 4 && segments[1] == "transactions" && segments[3] == "reconcile" {
            return Ok(classified(
                Action::BankTransactionReconcile {
                    id: id(segments, 2),
                },
                PINNED,
            ));
        }
        return Ok(classified(Action::BankOther, TRANSPORT));
    }
    // Service-payment native command (line 314): retained predicate
    // `parts[0]==='payments' || parts[0]==='bank'&&...` (bank handled
    // above). Exact action subpaths are gateway-pinned; the remaining
    // `payments` shapes fall through to the TS create/export arms.
    if s0 == "payments" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "confirm", "release"]) {
            return Ok(classified(
                Action::ServicePaymentAction {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "periods" && n == 1 {
        return Ok(classified(Action::PeriodCreate, PINNED));
    }
    if s0.starts_with("expense-setup") {
        let step = segments.get(1).copied().unwrap_or_default();
        if s0 != "expense-setup"
            || n != 2
            || !matches!(
                step,
                "charts" | "accounts" | "periods" | "rates" | "confirmations" | "mapping"
            )
        {
            return Err(err(404, "NOT_FOUND", "Expense setup resource not found."));
        }
        return Ok(classified(
            Action::ExpenseSetupCommand {
                step: match step {
                    "charts" => "charts",
                    "accounts" => "accounts",
                    "periods" => "periods",
                    "rates" => "rates",
                    "confirmations" => "confirmations",
                    _ => "mapping",
                },
            },
            CROSS,
        ));
    }
    // TS-executed families (lines 324-455), retained order per family.
    if s0 == "zero-usage-bills" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::ZeroUsageBillDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "instruments" && n == 1 {
        return Ok(classified(Action::InstrumentPrepare, PINNED));
    }
    if s0 == "instruments" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::InstrumentDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "runs" {
            return Ok(classified(
                Action::InstrumentRunPrepare {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "instrument-runs" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject"]) {
            return Ok(classified(
                Action::InstrumentRunDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "reverse" {
            return Ok(classified(
                Action::InstrumentRunReverse {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "asset-policies" && n == 1 {
        return Ok(classified(Action::AssetPolicyPrepare, PINNED));
    }
    if s0 == "asset-policies" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::AssetPolicyDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "runs" {
            return Ok(classified(
                Action::AssetPolicyRunPrepare {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "asset-policy-runs" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject"]) {
            return Ok(classified(
                Action::AssetPolicyRunDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "reverse" {
            return Ok(classified(
                Action::AssetPolicyRunReverse {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "book-adjustments" && n == 1 {
        return Ok(classified(Action::BookAdjustmentPrepare, PINNED));
    }
    if s0 == "book-adjustments" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject"]) {
            return Ok(classified(
                Action::BookAdjustmentDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "reverse" {
            return Ok(classified(
                Action::BookAdjustmentReverse {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "business-contracts" && n == 1 {
        return Ok(classified(Action::BusinessContractPrepare, PINNED));
    }
    if s0 == "business-contracts" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject", "cancel"]) {
            return Ok(classified(
                Action::BusinessContractDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "bill" {
            return Ok(classified(
                Action::BusinessContractBill {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "business-bills" && n == 3 && segments[2] == "corrections" {
        return Ok(classified(
            Action::BillingCorrectionPrepare {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "billing-corrections" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject"]) {
            return Ok(classified(
                Action::BillingCorrectionDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "business-bills" && n == 3 && segments[2] == "revisions" {
        return Ok(classified(
            Action::BusinessBillRevision {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "recognition-plans" && n == 1 {
        return Ok(classified(Action::RecognitionPrepare, PINNED));
    }
    if s0 == "recognition-plans" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject"]) {
            return Ok(classified(
                Action::RecognitionDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "reverse" {
            return Ok(classified(
                Action::RecognitionReverse {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "company-tools" && n == 1 {
        return Ok(classified(Action::CompanyToolSet, PINNED));
    }
    if s0 == "group-editions" && n == 1 {
        return Ok(classified(Action::GroupEditionPrepare, PINNED));
    }
    if s0 == "group-editions" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::GroupEditionDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "ownership-editions" && n == 1 {
        return Ok(classified(Action::OwnershipEditionPrepare, PINNED));
    }
    if s0 == "ownership-editions" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::OwnershipEditionDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "acquisition-editions" && n == 1 {
        return Ok(classified(Action::AcquisitionEditionPrepare, PINNED));
    }
    if s0 == "acquisition-editions" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::AcquisitionEditionDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "intercompany-pairs" && n == 1 {
        return Ok(classified(Action::IntercompanyPairPrepare, RUST));
    }
    if s0 == "intercompany-pairs" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["confirm", "reverse", "reject"]) {
            return Ok(classified(
                Action::IntercompanyPairDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "bank-csv-mappings" && n == 1 {
        return Ok(classified(Action::BankCsvMappingCreate, RUST));
    }
    if s0 == "bank-csv-imports" && n == 1 {
        return Ok(classified(Action::BankCsvImportCreate, RUST));
    }
    if s0 == "bank-match-groups" && n == 1 {
        return Ok(classified(Action::BankMatchGroupPropose, RUST));
    }
    if s0 == "bank-match-groups" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["confirm", "reverse", "reject"]) {
            return Ok(classified(
                Action::BankMatchGroupDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "collection-cases" && n == 1 {
        return Ok(classified(Action::CollectionCasePrepare, RUST));
    }
    if s0 == "collection-cases" && n == 3 && segments[2] == "revise" {
        return Ok(classified(
            Action::CollectionCaseRevise {
                id: id(segments, 1),
            },
            RUST,
        ));
    }
    if s0 == "collection-cases" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "cancel", "test-deliver"]) {
            return Ok(classified(
                Action::CollectionCaseDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "budget-revisions" && n == 1 {
        return Ok(classified(Action::BudgetRevisionPrepare, PINNED));
    }
    if s0 == "budget-revisions" && n == 2 && segments[1] == "import" {
        return Ok(classified(Action::BudgetImportCsv, PINNED));
    }
    if s0 == "forecasts" && n == 1 {
        return Ok(classified(Action::ForecastPrepare, PINNED));
    }
    if s0 == "report-definitions" && n == 1 {
        return Ok(classified(Action::ReportDefinitionPrepare, PINNED));
    }
    if matches!(s0, "budget-revisions" | "forecasts" | "report-definitions") && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::PlanDecide {
                    family: match s0 {
                        "budget-revisions" => "budget-revisions",
                        "forecasts" => "forecasts",
                        _ => "report-definitions",
                    },
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "report-definitions" && n == 3 && segments[2] == "snapshot" {
        return Ok(classified(
            Action::ReportSnapshot {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "dimensions" && n == 1 {
        return Ok(classified(Action::DimensionCreate, PINNED));
    }
    if s0 == "book-mappings" && n == 1 {
        return Ok(classified(Action::BookRulePrepare, PINNED));
    }
    if s0 == "book-mappings" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::BookRuleDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "tax-identities" && n == 1 {
        return Ok(classified(Action::TaxIdentityPrepare, DUE));
    }
    if s0 == "tax-identities" && n == 2 {
        return Ok(classified(
            Action::TaxIdentityEdit {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "tax-identities" && n == 3 && segments[2] == "decide" {
        return Ok(classified(
            Action::TaxIdentityDecide {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "withholding-months" && n == 1 {
        return Ok(classified(Action::WithholdingPackagePrepare, DUE));
    }
    if s0 == "withholding-months" && n == 3 && segments[2] == "decide" {
        return Ok(classified(
            Action::WithholdingPackageDecide {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "withholding-months" && n == 3 && segments[2] == "remit" {
        return Ok(classified(
            Action::WithholdingRemit {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "withholding-remittances" && n == 3 && segments[2] == "reverse" {
        return Ok(classified(
            Action::WithholdingRemittanceReverse {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "withholding" && n == 3 && segments[2] == "decide" {
        return Ok(classified(
            Action::WithholdingAssessmentDecide {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "invoices" && n == 3 && segments[2] == "issue-thai-tax-invoice" {
        return Ok(classified(
            Action::ThaiInvoiceIssue {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "thai-documents" && n == 3 && segments[2] == "changes" {
        return Ok(classified(
            Action::ThaiDocumentChangePrepare {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "thai-document-changes" && n == 3 && segments[2] == "decide" {
        return Ok(classified(
            Action::ThaiDocumentChangeDecide {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "statement-packages" && n == 1 {
        return Ok(classified(Action::StatementPackagePrepare, RUST));
    }
    if s0 == "statement-packages" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["issue", "reject", "cancel"]) {
            return Ok(classified(
                Action::StatementPackageDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "year-closings" && n == 1 {
        return Ok(classified(Action::YearClosingPrepare, PINNED));
    }
    if s0 == "year-closings" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "reject", "cancel"]) {
            return Ok(classified(
                Action::YearClosingDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "ai" {
        if n == 2 && segments[1] == "policy" {
            return Ok(classified(Action::AiPolicySave, PROVIDER));
        }
        if n == 2 && segments[1] == "prepare" {
            return Ok(classified(Action::AiPrepare, PROVIDER));
        }
        if n == 3 && segments[2] == "dismiss" {
            return Ok(classified(
                Action::AiDismiss {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        if n == 3 && segments[2] == "apply-draft" {
            return Ok(classified(
                Action::AiApplyDraft {
                    id: id(segments, 1),
                },
                PROVIDER,
            ));
        }
        return Err(err(404, "NOT_FOUND", "Finance AI action not found."));
    }
    let _ = s2;
    finish_post(segments, s0, n)
}

/// Remaining POST families (handler lines 395-455), in retained order.
fn finish_post(segments: &[&str], s0: &str, n: usize) -> Result<Classification, CatchAllError> {
    if s0 == "accounting-profiles" && n == 1 {
        return Ok(classified(Action::AccountingProfilePrepare, RUST));
    }
    if s0 == "accounting-profiles" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::AccountingProfileDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "tax-entries" && n == 1 {
        return Ok(classified(Action::VatEntryPrepare, DUE));
    }
    if s0 == "tax-entries" && n == 3 && segments[2] == "corrections" {
        return Ok(classified(
            Action::VatCorrectionPrepare {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "vat-corrections" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::VatCorrectionReview {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
    }
    if s0 == "tax-entries" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::VatEntryReview {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
    }
    if s0 == "vat-packages" && n == 1 {
        return Ok(classified(Action::VatPackagePrepare, DUE));
    }
    if s0 == "vat-packages" && n == 3 {
        match segments[2] {
            "approve" => {
                return Ok(classified(
                    Action::VatPackageApprove {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "export" => {
                return Ok(classified(
                    Action::VatPackageExportWorkpaper {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "file" => {
                return Ok(classified(
                    Action::VatPackageFile {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "supersede" => {
                return Ok(classified(
                    Action::VatPackageSupersede {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            _ => {}
        }
    }
    if s0 == "project-cost-allocations" && n == 1 {
        return Ok(classified(Action::ProjectCostCreate, CROSS));
    }
    if s0 == "project-cost-allocations" && n == 3 && segments[2] == "review" {
        return Ok(classified(
            Action::ProjectCostReview {
                id: id(segments, 1),
            },
            CROSS,
        ));
    }
    if s0 == "calculation-runs" && n == 1 {
        return Ok(classified(Action::CalculationRunCreate, PINNED));
    }
    if s0 == "calculation-runs" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["review", "approve", "reject"]) {
            return Ok(classified(
                Action::CalculationRunDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "intercompany" && n == 1 {
        return Ok(classified(Action::IntercompanyCreate, RUST));
    }
    if s0 == "intercompany" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["match", "settle", "eliminate"]) {
            return Ok(classified(
                Action::IntercompanyDecide {
                    id: id(segments, 1),
                    action: a,
                },
                RUST,
            ));
        }
    }
    if s0 == "group-entities" && n == 1 {
        return Ok(classified(Action::GroupEntityCreate, RUST));
    }
    if s0 == "consolidation-runs" && n == 3 && segments[2] == "eliminations" {
        return Ok(classified(
            Action::ConsolidationEliminationCreate {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "consolidation-eliminations" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "post"]) {
            return Ok(classified(
                Action::ConsolidationEliminationDecide {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
    }
    if s0 == "consolidation-runs" && n == 1 {
        return Ok(classified(Action::ConsolidationRunCreate, DUE));
    }
    if s0 == "consolidation-runs" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["review", "approve", "publish"]) {
            return Ok(classified(
                Action::ConsolidationRunDecide {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
    }
    if s0 == "accrual-schedules" && n == 1 {
        return Ok(classified(Action::AccrualScheduleCreate, DUE));
    }
    if s0 == "accrual-schedules" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "cancel"]) {
            return Ok(classified(
                Action::AccrualScheduleDecide {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
        if segments[2] == "prepare" {
            return Ok(classified(
                Action::AccrualRunPrepare {
                    id: id(segments, 1),
                },
                DUE,
            ));
        }
    }
    if s0 == "accrual-runs" && n == 3 && segments[2] == "post" {
        return Ok(classified(
            Action::AccrualRunPost {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "fx-revaluations" && n == 1 {
        return Ok(classified(Action::FxRevaluationPrepare, PINNED));
    }
    if s0 == "fx-revaluations" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "reject"]) {
            return Ok(classified(
                Action::FxRevaluationDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
    }
    if s0 == "periods" && n == 3 && segments[2] == "close-checks" {
        return Ok(classified(
            Action::PeriodCloseChecks {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "supplier-batches" && n == 1 {
        return Ok(classified(Action::SupplierBatchCreate, PINNED));
    }
    if s0 == "supplier-batches" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["approve", "cancel"]) {
            return Ok(classified(
                Action::SupplierBatchDecide {
                    id: id(segments, 1),
                    action: a,
                },
                PINNED,
            ));
        }
        if segments[2] == "export" {
            return Ok(classified(
                Action::SupplierBatchExport {
                    id: id(segments, 1),
                },
                PINNED,
            ));
        }
    }
    if s0 == "supplier-instructions" && n == 3 && segments[2] == "result" {
        return Ok(classified(
            Action::SupplierInstructionResult {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "supplier-instructions" && n == 3 && segments[2] == "confirm" {
        return Ok(classified(
            Action::SupplierInstructionConfirm {
                id: id(segments, 1),
            },
            PINNED,
        ));
    }
    if s0 == "refunds" && n == 3 && segments[2] == "approve" {
        return Ok(classified(
            Action::RefundApprove {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "refunds" && n == 3 && segments[2] == "instructions" {
        return Ok(classified(
            Action::RefundInstructionPrepare {
                id: id(segments, 1),
            },
            DUE,
        ));
    }
    if s0 == "refund-instructions" && n == 2 && segments[1] == "export" {
        return Ok(classified(Action::RefundInstructionsExport, DUE));
    }
    if s0 == "refund-instructions" && n == 3 {
        match segments[2] {
            "bank-evidence" => {
                return Ok(classified(
                    Action::RefundBankEvidence {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "confirm" => {
                return Ok(classified(
                    Action::RefundInstructionConfirm {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "exception" => {
                return Ok(classified(
                    Action::RefundInstructionException {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            _ => {}
        }
    }
    if s0 == "setup" && n == 2 && segments[1] == "starter" {
        return Ok(classified(Action::FinanceStarterCreate, DUE));
    }
    if s0 == "parties" && n == 1 {
        return Ok(classified(Action::PartyCreate, DUE));
    }
    if s0 == "invoices" && n == 1 {
        return Ok(classified(Action::InvoiceCreate, DUE));
    }
    if s0 == "payments" && n == 1 {
        return Ok(classified(Action::PaymentCreate, DUE));
    }
    if s0 == "payments" && n == 2 && segments[1] == "export" {
        return Ok(classified(Action::PaymentExportReleased, DUE));
    }
    if s0 == "tax-codes" && n == 1 {
        return Ok(classified(Action::TaxCodeCreate, DUE));
    }
    if s0 == "assets" && n == 1 {
        return Ok(classified(Action::AssetCreate, DUE));
    }
    if s0 == "assets" && n == 3 {
        match segments[2] {
            "edit" => {
                return Ok(classified(
                    Action::AssetEdit {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "cancel" => {
                return Ok(classified(
                    Action::AssetCancel {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "activate" => {
                return Ok(classified(
                    Action::AssetActivate {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "depreciate" => {
                return Ok(classified(
                    Action::AssetDepreciate {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            "disposals" => {
                return Ok(classified(
                    Action::AssetDisposalPrepare {
                        id: id(segments, 1),
                    },
                    DUE,
                ));
            }
            _ => {}
        }
    }
    if s0 == "asset-disposals" && n == 3 {
        if let Some(a) = sub_action(segments, 2, &["post", "cancel"]) {
            return Ok(classified(
                Action::AssetDisposalDecide {
                    id: id(segments, 1),
                    action: a,
                },
                DUE,
            ));
        }
    }
    if s0 == "budgets" && n == 1 {
        return Ok(classified(Action::BudgetCreate, DUE));
    }
    if s0 == "expenses" {
        return Ok(classified(Action::ExpensesMoved, DUE));
    }
    if s0 == "leases" && n == 1 {
        return Ok(classified(Action::LeaseCreate, DUE));
    }
    if s0 == "loans" && n == 1 {
        return Ok(classified(Action::LoanCreate, DUE));
    }
    if s0 == "revenue-contracts" && n == 1 {
        return Ok(classified(Action::RevenueContractCreate, DUE));
    }
    if s0 == "revenue-obligations" && n == 1 {
        return Ok(classified(Action::RevenueObligationCreate, DUE));
    }
    Err(not_found())
}

impl Action {
    /// Retained TS service/transport name behind this branch (the
    /// deletion target or the pinned native owner, per disposition).
    pub fn service(&self) -> &'static str {
        use Action::*;
        match self {
            JournalEditWorkspace { .. } => "nativeJournalEditReadback",
            JournalCreateWorkspace { .. } => "nativeJournalCreateReadback",
            JournalReverseWorkspace { .. } => "nativeJournalReverseReadback",
            JournalWorkspace { .. } => {
                "nativeFieldJournalWorkspaceReadback/nativeJournalPostReadback"
            }
            BankWorkspace => "nativeFinanceBankHttpGet",
            ExpenseSetupWorkspace => "expensePostingPrerequisites+expensePostingSetup",
            DueDraftWorkspace => "financeDueWorkspace",
            GroupEditionWorkspace => "groupExpansionWorkspace",
            GroupEditionExport { .. } => "groupReportEditionExport",
            InstrumentWorkspace => "instrumentWorkspace",
            AssetPolicyWorkspace => "assetPolicyWorkspace",
            BookAdjustmentWorkspace => "bookAdjustmentWorkspace",
            BusinessContractWorkspace => "businessContractWorkspace",
            CompanyToolsList => "financeCompanyTools",
            BankMatchGroupWorkspace => "bankAutomationWorkspace",
            CollectionWorkspace => "collectionWorkspace",
            CashForecast => "cashDueForecast",
            BookMappingWorkspace => "financeBookWorkspace",
            PlanningWorkspace => "financePlanningWorkspace",
            BudgetActuals { .. } => "budgetActuals",
            ReportSnapshotExport { .. } => "exportFinancialReport",
            ReportingWorkspace => "reportingWorkspace",
            StatementPackageDetail { .. } => "statementPackageDetail",
            StatementPackageExport { .. } => "statementPackageExport",
            AssetPage => "assetPage",
            AssetDetail { .. } => "assetDetail",
            AiWorkspace => "financeAiWorkspace",
            AccountingProfiles => "accountingProfiles",
            FinancialEvents => "financialEvents",
            TaxIdentityWorkspace => "taxIdentityWorkspace",
            WithholdingMonthWorkspace => "withholdingMonthlyWorkspace",
            WithholdingMonthExport { .. } => "withholdingPackageExport",
            WithholdingWorkspace => "withholdingWorkspace",
            ThaiDocumentDetail { .. } => "thaiDocumentDetail",
            ThaiDocumentExport { .. } => "thaiDocumentExport",
            TaxRegisterWorkspace => "vatWorkspace",
            TaxEntryDetail { .. } => "taxEntryDetail",
            VatCorrectionDetail { .. } => "vatCorrectionDetail",
            VatPackageDetail { .. } => "vatPackageDetail",
            VatPackageExport { .. } => "vatPackageExport",
            ChartList => "financeChartListNative",
            ChartAccountsGone | InvoicesGone | PaymentsGone | TrialBalanceGone | StatementsGone => {
                "gateway pin (deleted TS arm)"
            }
            SupplierBatchExportRecovery { .. } => "nativeSupplierBatchExportRecovery",
            SupplierBatches { .. } => "listSupplierBatches/supplierBatchWorkspace",
            RefundInstructionExportRecover { .. } => "recoverRefundExport",
            Refunds { .. } => "listRefunds/refundWorkspace",
            PeriodWorkspace { .. } => "nativePeriodCloseWorkspace",
            PeriodList => "financeEntrypointQueries.allPeriods",
            ProjectCostAllocations => "listProjectCostAllocations",
            ServiceInvoiceReadback { .. } => "nativeServiceInvoiceReadback",
            SupplierBillDetail { .. } => "nativeSupplierBillDetail",
            ServicePaymentReadback { .. } => "nativeServicePaymentReadback",
            Aging { .. } => "nativeFinanceAging",
            EngineWorkspace => "financeEngineWorkspace",
            IntercompanyWorkspace | GroupEntityWorkspace => "intercompanyWorkspace",
            ConsolidationRunWorkspace => "consolidationRunWorkspace",
            AccrualSchedulePage => "accrualSchedulePage",
            CalculationRunDetail { .. } => "calculationRunDetail",
            InvoicePost { .. } => "nativeServiceInvoicePost",
            InvoiceConfirmNoCharge { .. } => "nativeServiceNoCharge",
            InvoiceEdit { .. } => "nativeSalesInvoiceEdit",
            InvoiceVoid { .. } => "nativeSalesInvoiceVoid",
            PeriodCloseAction { .. } => "nativePeriodClose",
            RevenueRecognize { .. } => "nativeRevenueRecognition",
            DueDraftCreate => "nativeDueDraftSchedule",
            DueDraftDecide { .. } => "nativeDueDraftDecide",
            OpeningBalance { .. } => "nativeOpeningBalance",
            BankStatementsImport
            | BankGenericImport
            | BankTransactionReconcile { .. }
            | BankOther => "nativeFinanceBankCommand",
            ServicePaymentAction { .. } => "nativeServicePaymentCommand",
            PeriodCreate => "nativeFinanceSetupCommand",
            ExpenseSetupCommand { step } => match *step {
                "charts" => "createExpensePostingChart",
                "accounts" => "createExpensePostingAccount",
                "periods" => "createExpensePostingPeriod",
                "rates" => "confirmExpensePostingRate",
                "confirmations" => "expensePostingPrerequisiteConfirmation",
                _ => "initializeExpensePostingSetup",
            },
            ZeroUsageBillDecide { .. } => "decideNoChargeBilling",
            InstrumentPrepare => "prepareInstrument",
            InstrumentDecide { .. } => "decideInstrument",
            InstrumentRunPrepare { .. } => "prepareInstrumentRun",
            InstrumentRunDecide { .. } => "decideInstrumentRun",
            InstrumentRunReverse { .. } => "reverseInstrumentRun",
            AssetPolicyPrepare => "prepareAssetPolicy",
            AssetPolicyDecide { .. } => "decideAssetPolicy",
            AssetPolicyRunPrepare { .. } => "prepareAssetPolicyRun",
            AssetPolicyRunDecide { .. } => "decideAssetPolicyRun",
            AssetPolicyRunReverse { .. } => "reverseAssetPolicyRun",
            BookAdjustmentPrepare => "prepareBookAdjustment",
            BookAdjustmentDecide { .. } => "decideBookAdjustment",
            BookAdjustmentReverse { .. } => "reverseBookAdjustment",
            BusinessContractPrepare => "prepareBusinessContract",
            BusinessContractDecide { .. } => "decideBusinessContract",
            BusinessContractBill { .. } => "prepareBusinessBilling",
            BillingCorrectionPrepare { .. } => "prepareBillingCorrection",
            BillingCorrectionDecide { .. } => "decideBillingCorrection",
            BusinessBillRevision { .. } => "prepareBusinessBillingRevision",
            RecognitionPrepare => "prepareRecognitionRun",
            RecognitionDecide { .. } => "decideRecognitionRun",
            RecognitionReverse { .. } => "reverseRecognitionRun",
            CompanyToolSet => "setFinanceCompanyTool",
            GroupEditionPrepare => "prepareGroupReportEdition",
            GroupEditionDecide { .. } => "decideGroupReportEdition",
            OwnershipEditionPrepare => "prepareOwnershipEdition",
            OwnershipEditionDecide { .. } => "decideOwnershipEdition",
            AcquisitionEditionPrepare => "prepareAcquisitionEdition",
            AcquisitionEditionDecide { .. } => "decideAcquisitionEdition",
            IntercompanyPairPrepare => "prepareIntercompanyPair",
            IntercompanyPairDecide { .. } => "decideIntercompanyPair",
            BankCsvMappingCreate => "createBankCsvMapping",
            BankCsvImportCreate => "importMappedBankCsv",
            BankMatchGroupPropose => "proposeBankMatchGroup",
            BankMatchGroupDecide { .. } => "decideBankMatchGroup",
            CollectionCasePrepare => "prepareCollectionCase",
            CollectionCaseRevise { .. } => "reviseCollectionCase",
            CollectionCaseDecide { .. } => "decideCollectionCase",
            BudgetRevisionPrepare => "prepareBudgetEdition",
            BudgetImportCsv => "importBudgetCsv",
            ForecastPrepare => "prepareForecastEdition",
            ReportDefinitionPrepare => "prepareFinancialReport",
            PlanDecide { .. } => "decideFinancePlan",
            ReportSnapshot { .. } => "snapshotFinancialReport",
            DimensionCreate => "createFinanceDimension",
            BookRulePrepare => "prepareBookRule",
            BookRuleDecide { .. } => "decideBookRule",
            TaxIdentityPrepare | TaxIdentityEdit { .. } => "prepareTaxIdentity",
            TaxIdentityDecide { .. } => "decideTaxIdentity",
            WithholdingPackagePrepare => "prepareWithholdingPackage",
            WithholdingPackageDecide { .. } => "decideWithholdingPackage",
            WithholdingRemit { .. } => "remitWithholdingPackage",
            WithholdingRemittanceReverse { .. } => "reverseWithholdingRemittance",
            WithholdingAssessmentDecide { .. } => "decideWithholdingAssessment",
            ThaiInvoiceIssue { .. } => "issueThaiTaxInvoice",
            ThaiDocumentChangePrepare { .. } => "prepareThaiDocumentChange",
            ThaiDocumentChangeDecide { .. } => "decideThaiDocumentChange",
            StatementPackagePrepare => "prepareStatementPackage",
            StatementPackageDecide { .. } => "decideStatementPackage",
            YearClosingPrepare => "prepareYearClosing",
            YearClosingDecide { .. } => "decideYearClosing",
            AiPolicySave => "saveFinanceAiPolicy",
            AiPrepare => "queueFinanceAi",
            AiDismiss { .. } => "dismissFinanceAi",
            AiApplyDraft { .. } => "applyFinanceAiDraft",
            AccountingProfilePrepare => "prepareAccountingProfile",
            AccountingProfileDecide { .. } => "decideAccountingProfile",
            VatEntryPrepare => "prepareVatEntry",
            VatCorrectionPrepare { .. } => "prepareVatCorrection",
            VatCorrectionReview { .. } => "reviewVatCorrection",
            VatEntryReview { .. } => "reviewVatEntry",
            VatPackagePrepare => "prepareVatPackage",
            VatPackageApprove { .. } => "approveVatPackage",
            VatPackageExportWorkpaper { .. } => "exportVatWorkpaper",
            VatPackageFile { .. } => "recordVatFiling",
            VatPackageSupersede { .. } => "supersedeVatPackage",
            ProjectCostCreate | ProjectCostReview { .. } => "nativeProjectCommand",
            CalculationRunCreate => "createCalculationRun",
            CalculationRunDecide { .. } => "decideCalculationRun",
            IntercompanyCreate => "createIntercompany",
            IntercompanyDecide { .. } => "decideIntercompany",
            GroupEntityCreate => "createGroupEntity",
            ConsolidationEliminationCreate { .. } => "createConsolidationElimination",
            ConsolidationEliminationDecide { .. } => "decideConsolidationElimination",
            ConsolidationRunCreate => "createConsolidationRun",
            ConsolidationRunDecide { .. } => "decideConsolidationRun",
            AccrualScheduleCreate => "createAccrualSchedule",
            AccrualScheduleDecide { .. } => "decideAccrualSchedule",
            AccrualRunPrepare { .. } => "prepareAccrualRun",
            AccrualRunPost { .. } => "postAccrualRun",
            FxRevaluationPrepare => "prepareFxRevaluation",
            FxRevaluationDecide { .. } => "decideFxRevaluation",
            PeriodCloseChecks { .. } => "snapshotCloseChecks",
            SupplierBatchCreate => "nativeSupplierBatchCreate",
            SupplierBatchDecide { .. } => "nativeSupplierBatchDecision",
            SupplierBatchExport { .. } => "nativeSupplierBatchExport",
            SupplierInstructionResult { .. } => "nativeSupplierInstructionResult",
            SupplierInstructionConfirm { .. } => "nativeSupplierInstructionConfirm",
            RefundApprove { .. } => "approveRefund",
            RefundInstructionPrepare { .. } => "prepareRefundInstruction",
            RefundInstructionsExport => "exportRefundInstructions",
            RefundBankEvidence { .. } => "importRefundBankEvidence",
            RefundInstructionConfirm { .. } => "confirmRefundInstruction",
            RefundInstructionException { .. } => "recordRefundException",
            FinanceStarterCreate => "createFinanceStarter",
            PartyCreate => "createParty",
            InvoiceCreate => "createInvoice",
            PaymentCreate => "createPayment",
            PaymentExportReleased => "gateway-selected payment export (retained 503 arm)",
            TaxCodeCreate => "createTaxCode",
            AssetCreate => "createAsset",
            AssetEdit { .. } => "editAsset",
            AssetCancel { .. } => "cancelDraftAsset",
            AssetActivate { .. } => "activateAsset",
            AssetDepreciate { .. } => "depreciateAsset",
            AssetDisposalPrepare { .. } => "prepareAssetDisposal",
            AssetDisposalDecide { .. } => "decideAssetDisposal",
            BudgetCreate => "createBudget",
            ExpensesMoved => "EXPENSE_API_MOVED (410)",
            LeaseCreate => "createLease",
            LoanCreate => "createLoan",
            RevenueContractCreate => "createRevenueContract",
            RevenueObligationCreate => "createRevenueObligation",
        }
    }

    /// Retained success status. GET is always 200; POST creations are
    /// 201 and the AI queue is 202 (handler lines cited in the report).
    /// Transport/pinned actions answer from their native owner, so the
    /// 200 here is a placeholder only.
    pub fn success_status(&self) -> u16 {
        use Action::*;
        match self {
            AiPrepare => 202,
            ExpenseSetupCommand { step } => {
                if *step == "confirmations" {
                    200
                } else {
                    201
                }
            }
            InstrumentPrepare
            | InstrumentRunPrepare { .. }
            | AssetPolicyPrepare
            | AssetPolicyRunPrepare { .. }
            | BookAdjustmentPrepare
            | BusinessContractPrepare
            | BusinessContractBill { .. }
            | BillingCorrectionPrepare { .. }
            | BusinessBillRevision { .. }
            | RecognitionPrepare
            | GroupEditionPrepare
            | OwnershipEditionPrepare
            | AcquisitionEditionPrepare
            | IntercompanyPairPrepare
            | BankCsvMappingCreate
            | BankCsvImportCreate
            | BankMatchGroupPropose
            | CollectionCasePrepare
            | CollectionCaseRevise { .. }
            | BudgetRevisionPrepare
            | BudgetImportCsv
            | ForecastPrepare
            | ReportDefinitionPrepare
            | ReportSnapshot { .. }
            | DimensionCreate
            | BookRulePrepare
            | TaxIdentityPrepare
            | WithholdingPackagePrepare
            | ThaiInvoiceIssue { .. }
            | ThaiDocumentChangePrepare { .. }
            | StatementPackagePrepare
            | YearClosingPrepare
            | AccountingProfilePrepare
            | VatEntryPrepare
            | VatCorrectionPrepare { .. }
            | VatPackagePrepare
            | ProjectCostCreate
            | CalculationRunCreate
            | IntercompanyCreate
            | GroupEntityCreate
            | ConsolidationEliminationCreate { .. }
            | ConsolidationRunCreate
            | AccrualScheduleCreate
            | AccrualRunPrepare { .. }
            | FxRevaluationPrepare
            | RefundInstructionPrepare { .. }
            | RefundBankEvidence { .. }
            | FinanceStarterCreate
            | PartyCreate
            | InvoiceCreate
            | PaymentCreate
            | TaxCodeCreate
            | AssetCreate
            | AssetDisposalPrepare { .. }
            | BudgetCreate
            | LeaseCreate
            | LoanCreate
            | RevenueContractCreate
            | RevenueObligationCreate => 201,
            _ => 200,
        }
    }

    /// Retained miss error when a native transport returns nothing:
    /// 404 for the three journal readbacks, the exact 503s for the
    /// fail-closed transports, `None` where the transport owns its
    /// errors or the handler falls through to later arms.
    pub fn transport_unavailable(&self) -> Option<CatchAllError> {
        use Action::*;
        let message = match self {
            JournalEditWorkspace { .. }
            | JournalCreateWorkspace { .. }
            | JournalReverseWorkspace { .. } => {
                return Some(err(404, "NOT_FOUND", "Journal not found."));
            }
            JournalWorkspace { .. } => {
                "The native Finance journal-workspace service is unavailable."
            }
            BankWorkspace => "The native Finance bank service is unavailable.",
            SupplierBatchExportRecovery { .. } => {
                "The native Finance supplier-batch export recovery service is unavailable."
            }
            PeriodWorkspace { .. } => {
                "The native Finance period-close workspace service is unavailable."
            }
            InvoicePost { .. } => "The native Finance service-invoice post service is unavailable.",
            InvoiceEdit { .. } => "The native Finance sales-invoice edit service is unavailable.",
            InvoiceVoid { .. } => "The native Finance sales-invoice void service is unavailable.",
            PeriodCloseAction { .. } => "The native Finance period-close service is unavailable.",
            RevenueRecognize { .. } => {
                "The native Finance revenue-recognition service is unavailable."
            }
            DueDraftCreate => "The native Finance due-draft schedule service is unavailable.",
            DueDraftDecide { .. } => {
                "The native Finance due-draft decision service is unavailable."
            }
            OpeningBalance { .. } => "The native Finance opening-balance service is unavailable.",
            BankStatementsImport => "The native Finance bank import service is unavailable.",
            BankTransactionReconcile { .. } => {
                "The native Finance bank reconciliation service is unavailable."
            }
            PeriodCreate => "The native Finance period-create service is unavailable.",
            SupplierBatchCreate => "The native Finance supplier-batch service is unavailable.",
            SupplierBatchDecide { .. } => {
                "The native Finance supplier-batch decision service is unavailable."
            }
            SupplierBatchExport { .. } => {
                "The native Finance supplier-batch export service is unavailable."
            }
            SupplierInstructionResult { .. } => {
                "The native Finance supplier-bank-result service is unavailable."
            }
            SupplierInstructionConfirm { .. } => {
                "The native Finance supplier-payment confirmation service is unavailable."
            }
            _ => return None,
        };
        Some(native_unavailable(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(segments: &[&str]) -> Result<Classification, CatchAllError> {
        classify_get(segments, GetQuery::default())
    }

    fn post(segments: &[&str]) -> Result<Classification, CatchAllError> {
        classify_post(segments)
    }

    #[test]
    fn journal_workspaces_win_before_actor_and_gate() {
        for (tail, _name) in [
            ("edit-workspace", "edit"),
            ("create-workspace", "create"),
            ("reversal-workspace", "reversal"),
            ("workspace", "post"),
        ] {
            let c = get(&["journals", "j-1", tail]).expect("journal workspace");
            assert_eq!(
                c.disposition,
                if tail == "workspace" {
                    Disposition::NativePinned
                } else {
                    Disposition::NativeTransport
                }
            );
            assert!(matches!(
                c.action,
                Action::JournalEditWorkspace { .. }
                    | Action::JournalCreateWorkspace { .. }
                    | Action::JournalReverseWorkspace { .. }
                    | Action::JournalWorkspace { .. }
            ));
        }
        assert_eq!(get(&["journals", "j-1", "other"]).unwrap_err(), not_found());
    }

    #[test]
    fn expense_setup_prefix_and_query_traps() {
        assert_eq!(
            get(&["expense-setup-x"]).unwrap_err().message,
            "Expense setup resource not found."
        );
        assert_eq!(
            get(&["expense-setup", "charts"]).unwrap_err().code,
            "NOT_FOUND"
        );
        let q = GetQuery {
            has_any: true,
            ..Default::default()
        };
        let e = classify_get(&["expense-setup"], q).unwrap_err();
        assert_eq!((e.status, e.code), (422, "VALIDATION_FAILED"));
        assert_eq!(
            post(&["expense-setup", "bogus"]).unwrap_err().message,
            "Expense setup resource not found."
        );
        let c = post(&["expense-setup", "charts"]).expect("charts step");
        assert_eq!(c.disposition, Disposition::CrossOwner);
        assert_eq!(c.action.success_status(), 201);
        let c = post(&["expense-setup", "confirmations"]).expect("confirmations step");
        assert_eq!(c.action.success_status(), 200);
    }

    #[test]
    fn pinned_gone_and_any_length_arms() {
        assert!(matches!(
            get(&["invoices"]).unwrap().action,
            Action::InvoicesGone
        ));
        assert!(matches!(
            get(&["charts", "c1", "accounts"]).unwrap().action,
            Action::ChartAccountsGone
        ));
        assert!(matches!(
            get(&["charts"]).unwrap().action,
            Action::ChartList
        ));
        assert!(matches!(
            get(&["payments"]).unwrap().action,
            Action::PaymentsGone
        ));
        assert!(matches!(
            get(&["trial-balance"]).unwrap().action,
            Action::TrialBalanceGone
        ));
        assert!(matches!(
            get(&["statements", "x"]).unwrap().action,
            Action::StatementsGone
        ));
        assert!(matches!(
            get(&["accounting-profiles", "a", "b"]).unwrap().action,
            Action::AccountingProfiles
        ));
        assert!(matches!(
            get(&["periods", "a", "b"]).unwrap().action,
            Action::PeriodList
        ));
        assert!(matches!(get(&["payables", "a", "b"]).unwrap_err(), e if e == not_found()));
        assert!(matches!(get(&["calculation-runs"]).unwrap_err(), e if e == not_found()));
    }

    #[test]
    fn query_guards_match_retained_messages() {
        let e = get(&["aging"]).unwrap_err();
        assert_eq!(
            (e.status, e.code, e.message.as_str()),
            (
                422,
                "INVALID_AGING_KIND",
                "kind must be payable or receivable."
            )
        );
        let q = GetQuery {
            kind: Some("receivable"),
            ..Default::default()
        };
        assert!(matches!(
            classify_get(&["aging"], q).unwrap().action,
            Action::Aging { kind: "receivable" }
        ));
        let e = get(&["project-cost-allocations"]).unwrap_err();
        assert_eq!((e.status, e.code), (422, "PROJECT_ID_REQUIRED"));
        let q = GetQuery {
            project_id: Some("p1"),
            ..Default::default()
        };
        let c = classify_get(&["project-cost-allocations"], q).unwrap();
        assert_eq!(c.disposition, Disposition::CrossOwner);
    }

    #[test]
    fn accounting_profile_commands_are_rust_workspace() {
        let prepare = post(&["accounting-profiles"]).unwrap();
        assert_eq!(prepare.action, Action::AccountingProfilePrepare);
        assert_eq!(prepare.disposition, Disposition::RustWorkspace);
        assert_eq!(prepare.action.success_status(), 201);
        for action in ["approve", "reject"] {
            let decide = post(&["accounting-profiles", "profile-1", action]).unwrap();
            assert_eq!(
                decide.action,
                Action::AccountingProfileDecide {
                    id: "profile-1".to_owned(),
                    action,
                }
            );
            assert_eq!(decide.disposition, Disposition::RustWorkspace);
            assert_eq!(decide.action.success_status(), 200);
        }
        // Unknown decide sub-actions stay unclassified (handler 404 tail).
        assert_eq!(
            post(&["accounting-profiles", "profile-1", "post"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn intercompany_commands_are_rust_workspace() {
        for segments in [
            &["group-entities"][..],
            &["intercompany"][..],
            &["intercompany", "tx-1", "match"][..],
            &["intercompany", "tx-1", "settle"][..],
            &["intercompany", "tx-1", "eliminate"][..],
            &["intercompany-pairs"][..],
            &["intercompany-pairs", "pair-1", "confirm"][..],
            &["intercompany-pairs", "pair-1", "reverse"][..],
            &["intercompany-pairs", "pair-1", "reject"][..],
        ] {
            let classified = post(segments).unwrap();
            assert_eq!(
                classified.disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        assert_eq!(
            post(&["group-entities"]).unwrap().action.success_status(),
            201
        );
        assert_eq!(
            post(&["intercompany"]).unwrap().action.success_status(),
            201
        );
        assert_eq!(
            post(&["intercompany", "tx-1", "match"])
                .unwrap()
                .action
                .success_status(),
            200
        );
        assert_eq!(
            post(&["intercompany-pairs"])
                .unwrap()
                .action
                .success_status(),
            201
        );
        assert_eq!(
            post(&["intercompany-pairs", "pair-1", "confirm"])
                .unwrap()
                .action
                .success_status(),
            200
        );
        // Unknown decide sub-actions stay unclassified (handler 404 tail).
        assert_eq!(
            post(&["intercompany", "tx-1", "post"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["intercompany-pairs", "pair-1", "post"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn post_shape_traps() {
        // len-2 invoice POST is the pinned edit; len-1 is the TS create.
        assert_eq!(
            post(&["invoices", "i1"]).unwrap().disposition,
            Disposition::NativePinned
        );
        assert_eq!(
            post(&["invoices"]).unwrap().disposition,
            Disposition::TsOnly
        );
        // Service-payment predicate: only exact action subpaths pinned.
        let c = post(&["payments", "p1", "release"]).unwrap();
        assert!(matches!(
            c.action,
            Action::ServicePaymentAction {
                action: "release",
                ..
            }
        ));
        assert_eq!(post(&["payments", "p1"]).unwrap_err(), not_found());
        assert!(matches!(
            post(&["payments", "export"]).unwrap().action,
            Action::PaymentExportReleased
        ));
        assert!(matches!(
            post(&["payments"]).unwrap().action,
            Action::PaymentCreate
        ));
        // Bank family: exact pinned shapes, everything else transport.
        assert_eq!(
            post(&["bank", "statements", "import"]).unwrap().disposition,
            Disposition::NativePinned
        );
        assert!(matches!(
            post(&["bank", "transactions", "t1", "reconcile"])
                .unwrap()
                .action,
            Action::BankTransactionReconcile { .. }
        ));
        assert!(matches!(
            post(&["bank", "accounts"]).unwrap().action,
            Action::BankOther
        ));
        // Terminal arms.
        assert!(matches!(
            post(&["expenses", "anything"]).unwrap().action,
            Action::ExpensesMoved
        ));
        assert_eq!(
            post(&["ai", "bogus"]).unwrap_err().message,
            "Finance AI action not found."
        );
        let c = post(&["ai", "prepare"]).unwrap();
        assert_eq!(
            (c.disposition, c.action.success_status()),
            (Disposition::Provider, 202)
        );
        assert!(matches!(
            post(&["tax-identities", "t1"]).unwrap().action,
            Action::TaxIdentityEdit { .. }
        ));
        assert!(matches!(
            post(&["vat-packages", "v1", "file"]).unwrap().action,
            Action::VatPackageFile { .. }
        ));
        assert_eq!(post(&["nope"]).unwrap_err(), not_found());
        assert_eq!(post(&[]).unwrap_err(), not_found());
    }

    #[test]
    fn tax_get_workspaces_are_rust_workspace() {
        for segments in [
            &["tax-identities"][..],
            &["withholding"][..],
            &["thai-documents", "d1"][..],
            &["tax-register"][..],
            &["tax-entries", "e1"][..],
            &["vat-corrections", "c1"][..],
            &["vat-packages", "p1"][..],
        ] {
            assert_eq!(
                get(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        // The export siblings stay Provider; the POST families stay TsOnly.
        assert_eq!(
            get(&["thai-documents", "d1", "export"])
                .unwrap()
                .disposition,
            Disposition::Provider
        );
        assert_eq!(
            get(&["vat-packages", "p1", "export"]).unwrap().disposition,
            Disposition::Provider
        );
        assert_eq!(
            post(&["tax-identities"]).unwrap().disposition,
            Disposition::TsOnly
        );
    }

    #[test]
    fn company_get_workspaces_are_rust_workspace() {
        for segments in [
            &["planning"][..],
            &["budget-revisions", "b1", "actuals"][..],
            &["statement-packages"][..],
            &["year-closings"][..],
            &["statement-packages", "s1"][..],
            &["assets"][..],
            &["assets", "a1"][..],
        ] {
            assert_eq!(
                get(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        // The statement export sibling stays Provider; the planning and
        // reporting POST families stay TsOnly (budget-revisions POST
        // flipped NativePinned in Batch E2).
        assert_eq!(
            get(&["statement-packages", "s1", "export"])
                .unwrap()
                .disposition,
            Disposition::Provider
        );
        assert_eq!(
            post(&["budget-revisions"]).unwrap().disposition,
            Disposition::NativePinned
        );
        assert_eq!(
            post(&["statement-packages"]).unwrap().disposition,
            Disposition::RustWorkspace
        );
        assert_eq!(
            post(&["statement-packages", "s1", "issue"]).unwrap().disposition,
            Disposition::RustWorkspace
        );
    }

    #[test]
    fn ops_get_workspaces_are_rust_workspace() {
        for segments in [
            &["bank-match-groups"][..],
            &["collection-cases"][..],
            &["cash-forecast"][..],
            &["consolidation-runs"][..],
        ] {
            assert_eq!(
                get(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        // The consolidation POST family stays TsOnly; the
        // bank-match and collection-case POST families are
        // RustWorkspace.
        assert_eq!(
            post(&["bank-match-groups"]).unwrap().disposition,
            Disposition::RustWorkspace
        );
        assert_eq!(
            post(&["collection-cases"]).unwrap().disposition,
            Disposition::RustWorkspace
        );
        assert_eq!(
            post(&["consolidation-runs"]).unwrap().disposition,
            Disposition::TsOnly
        );
    }

    #[test]
    fn collection_commands_are_rust_workspace() {
        for segments in [
            &["collection-cases"][..],
            &["collection-cases", "c1", "revise"][..],
            &["collection-cases", "c1", "approve"][..],
            &["collection-cases", "c1", "cancel"][..],
            &["collection-cases", "c1", "test-deliver"][..],
        ] {
            assert_eq!(
                post(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        assert_eq!(Action::CollectionCasePrepare.success_status(), 201);
        assert_eq!(
            Action::CollectionCaseRevise { id: "c1".into() }.success_status(),
            201
        );
        assert_eq!(
            Action::CollectionCaseDecide {
                id: "c1".into(),
                action: "approve"
            }
            .success_status(),
            200
        );
    }

    #[test]
    fn bank_match_commands_are_rust_workspace() {
        for segments in [
            &["bank-csv-mappings"][..],
            &["bank-csv-imports"][..],
            &["bank-match-groups"][..],
            &["bank-match-groups", "g1", "confirm"][..],
            &["bank-match-groups", "g1", "reverse"][..],
            &["bank-match-groups", "g1", "reject"][..],
        ] {
            assert_eq!(
                post(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        assert_eq!(Action::BankCsvMappingCreate.success_status(), 201);
        assert_eq!(Action::BankCsvImportCreate.success_status(), 201);
        assert_eq!(Action::BankMatchGroupPropose.success_status(), 201);
        assert_eq!(
            Action::BankMatchGroupDecide {
                id: "g1".into(),
                action: "confirm"
            }
            .success_status(),
            200
        );
    }

    #[test]
    fn refund_get_workspaces_are_rust_workspace() {
        for segments in [
            &["refunds"][..],
            &["refunds", "r1"][..],
            &["refund-instructions", "i1", "export"][..],
        ] {
            assert_eq!(
                get(segments).unwrap().disposition,
                Disposition::RustWorkspace,
                "{segments:?}"
            );
        }
        // The refund POST families stay TsOnly.
        assert_eq!(
            post(&["refunds", "r1", "approve"]).unwrap().disposition,
            Disposition::TsOnly
        );
    }

    #[test]
    fn group_edition_workspace_and_posts_are_native_pinned() {
        assert_eq!(
            get(&["group-editions"]).unwrap().disposition,
            Disposition::RustWorkspace
        );
        // The export sibling stays Provider; the POST families
        // flipped TsOnly -> PINNED (Batch D first slice).
        assert_eq!(
            get(&["group-editions", "g1", "export"])
                .unwrap()
                .disposition,
            Disposition::Provider
        );
        let c = post(&["group-editions"]).unwrap();
        assert_eq!(c.action, Action::GroupEditionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareGroupReportEdition");
        for action in ["approve", "reject"] {
            let c = post(&["group-editions", "group-edition-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::GroupEditionDecide {
                    id: "group-edition-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideGroupReportEdition");
        }
        assert_eq!(
            post(&["group-editions", "group-edition-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["group-editions", "group-edition-1"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn ownership_edition_posts_are_native_pinned() {
        let c = post(&["ownership-editions"]).unwrap();
        assert_eq!(c.action, Action::OwnershipEditionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareOwnershipEdition");
        for action in ["approve", "reject"] {
            let c = post(&["ownership-editions", "ownership-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::OwnershipEditionDecide {
                    id: "ownership-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideOwnershipEdition");
        }
        assert_eq!(
            post(&["ownership-editions", "ownership-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["ownership-editions", "ownership-1"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn acquisition_edition_posts_are_native_pinned() {
        let c = post(&["acquisition-editions"]).unwrap();
        assert_eq!(c.action, Action::AcquisitionEditionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareAcquisitionEdition");
        for action in ["approve", "reject"] {
            let c = post(&["acquisition-editions", "acquisition-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::AcquisitionEditionDecide {
                    id: "acquisition-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideAcquisitionEdition");
        }
        assert_eq!(
            post(&["acquisition-editions", "acquisition-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["acquisition-editions", "acquisition-1"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn recognition_posts_are_native_pinned() {
        let c = post(&["recognition-plans"]).unwrap();
        assert_eq!(c.action, Action::RecognitionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareRecognitionRun");
        for action in ["post", "reject"] {
            let c = post(&["recognition-plans", "recognition-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::RecognitionDecide {
                    id: "recognition-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideRecognitionRun");
        }
        let c = post(&["recognition-plans", "recognition-1", "reverse"]).unwrap();
        assert_eq!(
            c.action,
            Action::RecognitionReverse {
                id: "recognition-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "reverseRecognitionRun");
        assert_eq!(
            post(&["recognition-plans", "recognition-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["recognition-plans", "recognition-1"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn company_tool_set_is_native_pinned() {
        let c = post(&["company-tools"]).unwrap();
        assert_eq!(c.action, Action::CompanyToolSet);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "setFinanceCompanyTool");
        assert_eq!(post(&["company-tools", "planning"]).unwrap_err(), not_found());
    }

    #[test]
    fn book_rule_and_dimension_posts_are_native_pinned() {
        let c = post(&["dimensions"]).unwrap();
        assert_eq!(c.action, Action::DimensionCreate);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "createFinanceDimension");
        let c = post(&["book-mappings"]).unwrap();
        assert_eq!(c.action, Action::BookRulePrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBookRule");
        for action in ["approve", "reject"] {
            let c = post(&["book-mappings", "rule-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::BookRuleDecide {
                    id: "rule-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideBookRule");
        }
        assert_eq!(
            post(&["book-mappings", "rule-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(post(&["dimensions", "x"]).unwrap_err(), not_found());
    }

    #[test]
    fn instrument_posts_are_native_pinned() {
        let c = post(&["instruments"]).unwrap();
        assert_eq!(c.action, Action::InstrumentPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareInstrument");
        for action in ["approve", "reject"] {
            let c = post(&["instruments", "instrument-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::InstrumentDecide {
                    id: "instrument-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideInstrument");
        }
        let c = post(&["instruments", "instrument-1", "runs"]).unwrap();
        assert_eq!(
            c.action,
            Action::InstrumentRunPrepare {
                id: "instrument-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareInstrumentRun");
        for action in ["post", "reject"] {
            let c = post(&["instrument-runs", "run-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::InstrumentRunDecide {
                    id: "run-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideInstrumentRun");
        }
        let c = post(&["instrument-runs", "run-1", "reverse"]).unwrap();
        assert_eq!(
            c.action,
            Action::InstrumentRunReverse {
                id: "run-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "reverseInstrumentRun");
        assert_eq!(
            post(&["instruments", "instrument-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(post(&["instruments", "instrument-1"]).unwrap_err(), not_found());
        assert_eq!(
            post(&["instrument-runs", "run-1", "approve"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn asset_policy_posts_are_native_pinned() {
        let c = post(&["asset-policies"]).unwrap();
        assert_eq!(c.action, Action::AssetPolicyPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareAssetPolicy");
        for action in ["approve", "reject"] {
            let c = post(&["asset-policies", "policy-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::AssetPolicyDecide {
                    id: "policy-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideAssetPolicy");
        }
        let c = post(&["asset-policies", "policy-1", "runs"]).unwrap();
        assert_eq!(
            c.action,
            Action::AssetPolicyRunPrepare {
                id: "policy-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareAssetPolicyRun");
        for action in ["post", "reject"] {
            let c = post(&["asset-policy-runs", "run-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::AssetPolicyRunDecide {
                    id: "run-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideAssetPolicyRun");
        }
        let c = post(&["asset-policy-runs", "run-1", "reverse"]).unwrap();
        assert_eq!(
            c.action,
            Action::AssetPolicyRunReverse {
                id: "run-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "reverseAssetPolicyRun");
        assert_eq!(
            post(&["asset-policies", "policy-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["asset-policies", "policy-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["asset-policy-runs", "run-1", "approve"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn business_contract_posts_are_native_pinned() {
        let c = post(&["business-contracts"]).unwrap();
        assert_eq!(c.action, Action::BusinessContractPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBusinessContract");
        for action in ["approve", "reject", "cancel"] {
            let c = post(&["business-contracts", "contract-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::BusinessContractDecide {
                    id: "contract-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideBusinessContract");
        }
        let c = post(&["business-contracts", "contract-1", "bill"]).unwrap();
        assert_eq!(
            c.action,
            Action::BusinessContractBill {
                id: "contract-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBusinessBilling");
    }

    #[test]
    fn book_adjustment_posts_are_native_pinned() {
        let c = post(&["book-adjustments"]).unwrap();
        assert_eq!(c.action, Action::BookAdjustmentPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBookAdjustment");
        for action in ["post", "reject"] {
            let c = post(&["book-adjustments", "adjustment-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::BookAdjustmentDecide {
                    id: "adjustment-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideBookAdjustment");
        }
        let c = post(&["book-adjustments", "adjustment-1", "reverse"]).unwrap();
        assert_eq!(
            c.action,
            Action::BookAdjustmentReverse {
                id: "adjustment-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "reverseBookAdjustment");
        assert_eq!(
            post(&["book-adjustments", "adjustment-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["book-adjustments", "adjustment-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["book-adjustments", "adjustment-1", "approve"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn billing_correction_posts_are_native_pinned() {
        let c = post(&["business-bills", "bill-1", "corrections"]).unwrap();
        assert_eq!(
            c.action,
            Action::BillingCorrectionPrepare {
                id: "bill-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBillingCorrection");
        for action in ["post", "reject"] {
            let c = post(&["billing-corrections", "correction-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::BillingCorrectionDecide {
                    id: "correction-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideBillingCorrection");
        }
        let c = post(&["business-bills", "bill-1", "revisions"]).unwrap();
        assert_eq!(
            c.action,
            Action::BusinessBillRevision {
                id: "bill-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBusinessBillingRevision");
        // `corrections` and `revisions` literals must not fall
        // through to each other or to the decide arms.
        assert!(post(&["business-bills", "bill-1", "bogus"]).is_err());
        assert!(post(&["billing-corrections", "correction-1", "bogus"]).is_err());
    }

    #[test]
    fn period_close_checks_are_native_pinned() {
        let c = post(&["periods", "period-1", "close-checks"]).unwrap();
        assert_eq!(
            c.action,
            Action::PeriodCloseChecks {
                id: "period-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 200);
        assert_eq!(c.action.service(), "snapshotCloseChecks");
        assert!(post(&["periods", "close-checks"]).is_err());
        assert!(post(&["periods", "period-1", "bogus"]).is_err());
    }

    #[test]
    fn plan_posts_are_native_pinned() {
        let c = post(&["budget-revisions"]).unwrap();
        assert_eq!(c.action, Action::BudgetRevisionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareBudgetEdition");
        let c = post(&["budget-revisions", "import"]).unwrap();
        assert_eq!(c.action, Action::BudgetImportCsv);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "importBudgetCsv");
        let c = post(&["forecasts"]).unwrap();
        assert_eq!(c.action, Action::ForecastPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareForecastEdition");
        let c = post(&["report-definitions"]).unwrap();
        assert_eq!(c.action, Action::ReportDefinitionPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareFinancialReport");
        for family in ["budget-revisions", "forecasts", "report-definitions"] {
            for action in ["approve", "reject"] {
                let c = post(&[family, "plan-1", action]).unwrap();
                assert_eq!(
                    c.action,
                    Action::PlanDecide {
                        family,
                        id: "plan-1".to_owned(),
                        action,
                    }
                );
                assert_eq!(c.disposition, Disposition::NativePinned);
                assert_eq!(c.action.success_status(), 200);
                assert_eq!(c.action.service(), "decideFinancePlan");
            }
        }
        let c = post(&["report-definitions", "plan-1", "snapshot"]).unwrap();
        assert_eq!(
            c.action,
            Action::ReportSnapshot {
                id: "plan-1".to_owned(),
            }
        );
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "snapshotFinancialReport");
        assert_eq!(
            post(&["budget-revisions", "plan-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["report-definitions", "plan-1", "bogus"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["forecasts", "plan-1", "snapshot"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn zero_usage_bills_are_native_pinned() {
        for action in ["approve", "reject"] {
            let c = post(&["zero-usage-bills", "bill-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::ZeroUsageBillDecide {
                    id: "bill-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideNoChargeBilling");
        }
        assert_eq!(post(&["zero-usage-bills"]).unwrap_err(), not_found());
        assert_eq!(
            post(&["zero-usage-bills", "bill-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["zero-usage-bills", "bill-1", "bogus"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn fx_posts_are_native_pinned() {
        let c = post(&["fx-revaluations"]).unwrap();
        assert_eq!(c.action, Action::FxRevaluationPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareFxRevaluation");
        for action in ["approve", "reject"] {
            let c = post(&["fx-revaluations", "run-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::FxRevaluationDecide {
                    id: "run-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideFxRevaluation");
        }
        assert_eq!(
            post(&["fx-revaluations", "run-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["fx-revaluations", "run-1", "bogus"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn year_closing_posts_are_native_pinned() {
        let c = post(&["year-closings"]).unwrap();
        assert_eq!(c.action, Action::YearClosingPrepare);
        assert_eq!(c.disposition, Disposition::NativePinned);
        assert_eq!(c.action.success_status(), 201);
        assert_eq!(c.action.service(), "prepareYearClosing");
        for action in ["post", "reject", "cancel"] {
            let c = post(&["year-closings", "closing-1", action]).unwrap();
            assert_eq!(
                c.action,
                Action::YearClosingDecide {
                    id: "closing-1".to_owned(),
                    action,
                }
            );
            assert_eq!(c.disposition, Disposition::NativePinned);
            assert_eq!(c.action.success_status(), 200);
            assert_eq!(c.action.service(), "decideYearClosing");
        }
        assert_eq!(
            post(&["year-closings", "closing-1"]).unwrap_err(),
            not_found()
        );
        assert_eq!(
            post(&["year-closings", "closing-1", "bogus"]).unwrap_err(),
            not_found()
        );
    }

    #[test]
    fn statuses_and_transport_misses() {
        assert_eq!(Action::InstrumentPrepare.success_status(), 201);
        assert_eq!(
            Action::InstrumentDecide {
                id: "i".into(),
                action: "approve"
            }
            .success_status(),
            200
        );
        let e = Action::JournalEditWorkspace { id: "j".into() }
            .transport_unavailable()
            .expect("404 miss");
        assert_eq!((e.status, e.message.as_str()), (404, "Journal not found."));
        let e = Action::BankWorkspace
            .transport_unavailable()
            .expect("503 miss");
        assert_eq!((e.status, e.code), (503, "NATIVE_FINANCE_UNAVAILABLE"));
        assert!(Action::BankOther.transport_unavailable().is_none());
        assert!(Action::InstrumentPrepare.transport_unavailable().is_none());
        assert_eq!(
            Action::PeriodList.service(),
            "financeEntrypointQueries.allPeriods"
        );
    }
}
