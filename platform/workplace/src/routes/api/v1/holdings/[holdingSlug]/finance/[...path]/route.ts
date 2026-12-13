import {nativeFieldJournalWorkspaceReadback} from '@erpx/finance-ui/public/server';
import {nativeServicePaymentReadback,nativeServiceInvoiceReadback} from '@erpx/finance-ui/public/server';
import {nativeFinanceBankCommand} from '@erpx/finance-ui/lib/native-finance-bank';
import {nativeFinanceBankHttpGet} from '@erpx/finance-ui/lib/native-finance-bank-read';
import {NativeFinanceReadError} from '@erpx/finance-ui/public/server';
import {isNativeServicePaymentRequest,nativeServicePaymentCommand} from '@erpx/finance-ui/public/server';
import { nativeServiceNoCharge,nativeServiceInvoicePost, nativeJournalEditReadback, nativeJournalCreateReadback, nativeJournalPostReadback, nativeJournalReverseReadback, nativeSalesInvoiceEdit, nativeSalesInvoiceVoid, nativeSupplierBillDetail, nativePeriodClose, nativePeriodCloseWorkspace, nativeFinanceSetupCommand, nativeOpeningBalance, nativeRevenueRecognition, nativeDueDraftSchedule, nativeDueDraftDecide } from "@erpx/finance-ui/public/server";
import {expensePostingPrerequisites,createExpensePostingChart,createExpensePostingAccount,createExpensePostingPeriod,confirmExpensePostingRate,expensePostingPrerequisiteConfirmation,expensePostingChartSchema,expensePostingAccountSchema,expensePostingPeriodSchema,expensePostingRateSchema,expensePostingPrerequisiteConfirmationSchema} from '@erpx/finance-server/public/expense-posting-prerequisites';
import {expensePostingSetup,initializeExpensePostingSetup,expensePostingSetupSchema} from '@erpx/commerce-server/public/expense-posting-setup';
import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {financeEntrypointQueries} from "@erpx/finance-server/public/entrypoint-queries";
import {prepareBillingCorrection,decideBillingCorrection,billingCorrectionSchema,billingCorrectionDecisionSchema} from "@erpx/finance-server/public/finance-billing-corrections";
import {instrumentWorkspace,prepareInstrument,decideInstrument,prepareInstrumentRun,decideInstrumentRun,reverseInstrumentRun,instrumentEditionSchema,instrumentDecisionSchema,instrumentRunSchema,instrumentReversalSchema} from "@erpx/finance-server/public/finance-instruments";
import {assetPolicyWorkspace,prepareAssetPolicy,decideAssetPolicy,prepareAssetPolicyRun,decideAssetPolicyRun,reverseAssetPolicyRun,assetPolicySchema,assetPolicyDecisionSchema,assetPolicyRunSchema,assetPolicyReversalSchema} from "@erpx/finance-server/public/finance-asset-policies";
import { financeAiWorkspace, saveFinanceAiPolicy, queueFinanceAi, dismissFinanceAi, applyFinanceAiDraft } from "@erpx/finance-server/public/finance-ai";
import { financeAiDecisionSchema } from "@erpx/finance-ui/lib/finance-ai";
import { holdingResources, runtimeEnv } from "../../../../../../../../../runtime/server/src/public/runtime";
import { accountingProfiles,prepareAccountingProfile,decideAccountingProfile,accountingProfileSchema,accountingProfileDecisionSchema,financialEvents } from "@erpx/finance-server/public/accounting-profiles";
import { vatWorkspace,vatPackageDetail,vatPackageExport,prepareVatEntry,reviewVatEntry,prepareVatCorrection,reviewVatCorrection,vatCorrectionDetail,taxEntryDetail,vatCorrectionSchema,prepareVatPackage,approveVatPackage,exportVatWorkpaper,recordVatFiling,supersedeVatPackage,vatEntrySchema,taxReviewSchema,vatPackageSchema,vatFilingSchema } from "@erpx/finance-server/public/finance-tax-register";
import {listSupplierBatches,supplierBatchWorkspace,supplierBatchSchema,supplierDecisionSchema,supplierExportSchema,supplierResultSchema,supplierConfirmSchema} from "@erpx/procurement-server/public/supplier-payments";
import {nativeSupplierBatchCreate,nativeSupplierBatchDecision,nativeSupplierBatchExport,nativeSupplierBatchExportRecovery,nativeSupplierInstructionConfirm,nativeSupplierInstructionResult} from "@erpx/finance-ui/public/server";
import {importRefundBankEvidence,refundBankEvidenceSchema,recoverRefundExport,listRefunds,refundWorkspace,approveRefund,prepareRefundInstruction,exportRefundInstructions,confirmRefundInstruction,recordRefundException,refundApprovalSchema,refundInstructionSchema,refundExportSchema,refundConfirmationSchema,refundExceptionSchema} from "@erpx/finance-server/public/refunds";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {prepareGroupReportEdition,decideGroupReportEdition,groupReportEditionExport,groupExpansionWorkspace,groupReportEditionSchema,groupReportDecisionSchema} from "@erpx/finance-server/public/finance-group-editions";
import {prepareOwnershipEdition,decideOwnershipEdition,prepareAcquisitionEdition,decideAcquisitionEdition,ownershipEditionSchema,acquisitionEditionSchema,groupEvidenceDecisionSchema} from "@erpx/finance-server/public/finance-group-ownership";
import {prepareIntercompanyPair,decideIntercompanyPair,intercompanyPairSchema,intercompanyPairDecisionSchema} from "@erpx/finance-server/public/finance-intercompany-pairs";
import {bookAdjustmentWorkspace,prepareBookAdjustment,decideBookAdjustment,reverseBookAdjustment,bookAdjustmentSchema,bookAdjustmentReversalSchema} from "@erpx/finance-server/public/finance-book-adjustments";
import { businessContractWorkspace,prepareBusinessContract,decideBusinessContract,prepareBusinessBilling,prepareRecognitionRun,decideRecognitionRun,reverseRecognitionRun,businessContractSchema,businessBillingSchema,businessDecisionSchema,recognitionRunSchema,recognitionReversalSchema } from "@erpx/finance-server/public/finance-business-contracts";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import {createFinanceStarter,financeStarterSchema} from "@erpx/finance-server/public/finance-starter";
import {createInvoice,createParty,createPayment,createTaxCode,taxCodeSchema,createAsset,assetSchema,depreciateAsset,createBudget,budgetSchema,createLease,leaseSchema,createLoan,loanSchema,createRevenueContract,revenueContractSchema,createRevenueObligation,revenueObligationSchema,financeChartListNative,partySchema,invoiceSchema,prepareFxRevaluation,prepareFxRevaluationSchema,decideFxRevaluation,decideFxRevaluationSchema} from '@erpx/finance-server/public/finance';
import {nativeFinanceAging} from '@erpx/finance-server/public/finance-invoice-read';
import { z } from "zod";
import {financeDueWorkspace} from "@erpx/finance-server/public/finance-due-drafts";
import {decideNoChargeBilling,prepareBusinessBillingRevision,billingRevisionSchema} from "@erpx/finance-server/public/finance-business-contracts";
import { bookRuleSchema,dimensionSchema,financeReviewSchema,financeBookWorkspace,createFinanceDimension,prepareBookRule,decideBookRule } from "@erpx/finance-server/public/finance-books";
import { budgetEditionSchema,forecastEditionSchema,financialReportSchema,prepareBudgetEdition,importBudgetCsv,prepareForecastEdition,prepareFinancialReport,decideFinancePlan,financePlanningWorkspace,budgetActuals,snapshotFinancialReport,exportFinancialReport } from "@erpx/finance-server/public/finance-planning";
import { financeCompanyTools,financeToolSchema,setFinanceCompanyTool } from "@erpx/finance-server/public/finance-company-tools";
import { bankCsvMappingSchema,bankCsvImportSchema,bankMatchGroupSchema,createBankCsvMapping,importMappedBankCsv,proposeBankMatchGroup,decideBankMatchGroup,bankAutomationWorkspace } from "@erpx/finance-server/public/finance-bank-automation";
import { collectionCaseSchema,reviseCollectionCaseSchema,reviseCollectionCase,prepareCollectionCase,decideCollectionCase,collectionWorkspace,cashDueForecast } from "@erpx/finance-server/public/finance-collections";
import { activateAsset,assetActivationSchema,assetDecisionSchema,assetDepreciationSchema,assetDetail,assetDisposalSchema,assetEditSchema,assetPage,cancelDraftAsset,decideAssetDisposal,editAsset,prepareAssetDisposal } from "@erpx/finance-server/public/finance-assets";
import { calculationDecisionSchema, calculationRunDetail, calculationRunSchema, createCalculationRun, decideCalculationRun, financeEngineWorkspace, snapshotCloseChecks } from "@erpx/finance-server/public/finance-engines";
import { consolidationDecisionSchema, consolidationEliminationDecisionSchema, consolidationEliminationSchema, consolidationRunSchema, consolidationRunWorkspace, createConsolidationElimination, createConsolidationRun, decideConsolidationElimination, decideConsolidationRun } from "@erpx/finance-server/public/finance-consolidation";
import { accrualRunPostSchema, accrualScheduleDecisionSchema, accrualSchedulePage, accrualScheduleSchema, createAccrualSchedule, decideAccrualSchedule, postAccrualRun, prepareAccrualRun } from "@erpx/finance-server/public/finance-accruals";
import { createGroupEntity, createIntercompany, decideIntercompany, groupEntitySchema, intercompanyDecisionSchema, intercompanyTransactionSchema, intercompanyWorkspace } from "@erpx/finance-server/public/finance-intercompany";
import { listProjectCostAllocations, projectCostAllocationDecisionSchema, projectCostAllocationSchema } from "@erpx/projects-server/public/project-actuals";
import { nativeProjectCommand } from "@erpx/projects-server/public/native-project-commands";
import { decideStatementPackage, decideYearClosing, prepareStatementPackage, prepareYearClosing, reportingDecisionSchema, reportingWorkspace, statementPackageDetail, statementPackageExport, statementPackageSchema, yearClosingSchema } from "@erpx/finance-server/public/finance-reporting";
import {decideTaxIdentity,prepareTaxIdentity,taxIdentityDecisionSchema,taxIdentitySchema,taxIdentityWorkspace} from "@erpx/finance-server/public/finance-tax-identities";
import {decideWithholdingPackage,prepareWithholdingPackage,remitWithholdingPackage,reverseWithholdingRemittance,withholdingMonthlyWorkspace,withholdingPackageExport,withholdingPackageSchema,withholdingPackageDecisionSchema,withholdingRemittanceSchema,withholdingRemittanceReversalSchema} from "@erpx/finance-server/public/finance-withholding-remittance";
import {decideWithholdingAssessment,withholdingDecisionSchema,withholdingWorkspace} from "@erpx/finance-server/public/finance-withholding";
import {decideThaiDocumentChange,issueThaiTaxInvoice,prepareThaiDocumentChange,thaiDocumentChangeSchema,thaiDocumentDecisionSchema,thaiDocumentDetail,thaiDocumentExport,thaiInvoiceIssueSchema} from "@erpx/finance-server/public/finance-thai-documents";

function command(request: Request) {
  return request.headers.get("Idempotency-Key");
}

async function body(request: Request) {
  try {
    return await request.json();
  } catch {
    throw new ApiError(422, "INVALID_JSON", "Request body must be valid JSON.");
  }
}

function needCommand(request: Request) {
  const id = command(request);
  if (!id) throw new ApiError(422, "IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.");
  return id;
}

function segments(path: string[]) {
  return path.filter(Boolean).map((part) => decodeURIComponent(part));
}

function nativeReadError(error: unknown) {
  if (!(error instanceof NativeFinanceReadError)) return undefined;
  if (error.code === "NATIVE_FINANCE_CONTEXT_CHANGED") return new ApiError(409, "WORK_CONTEXT_CHANGED", "Your work role changed. Reload and review before submitting.");
  const status = error.status && error.status >= 400 && error.status <= 599 ? error.status : 503;
  return new ApiError(status, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance service is unavailable.");
}

function nativeActor(actor: Awaited<ReturnType<typeof requireWorkContext>>, holdingSlug: string) {
  return actor.authority && actor.iam
    ? {
        userId: actor.userId,
        holdingId: actor.holdingId,
        holdingSlug,
        companyId: actor.companyId,
        branchId: actor.branchId,
        departmentId: actor.departmentId,
        assignmentId: actor.assignmentId,
        role: actor.role,
        assignmentScope: actor.assignmentScope,
        scope:
          actor.scope.kind === "holding"
            ? ({ kind: "holding" } as const)
            : actor.scope.kind === "branch"
              ? ({ kind: "branch" as const, branchSlug: actor.scope.branchSlug ?? "" })
              : {
                  kind: "department" as const,
                  branchSlug: actor.scope.branchSlug ?? undefined,
                  departmentSlug: actor.scope.departmentSlug ?? "",
                },
        authority: { revision: actor.authority.revision, assignmentVersion: actor.authority.assignmentVersion },
        modules: actor.modules,
        iam: { permissions: actor.iam.permissions },
      }
    : undefined;
}

function csvRows(csv: string) {
  const rows = csv.trim().split(/\r?\n/).filter(Boolean).map((row) => row.split(",").map((cell) => cell.trim()));
  if (rows.length < 2) throw new ApiError(422, "EMPTY_IMPORT", "CSV must include a header and at least one row.");
  const header = rows[0].map((cell) => cell.toLowerCase());
  return rows.slice(1).map((row) => Object.fromEntries(header.map((key, index) => [key, row[index] ?? ""])));
}

export const dynamic = "force-dynamic";

type FinanceRouteContext = { params: Promise<{ holdingSlug: string; path: string[] }> };

export async function GET(request: Request, context: FinanceRouteContext) {
  try {
    const { holdingSlug, path } = await context.params;
    const parts = segments(path);
    if (parts.length === 3 && parts[0] === "journals" && parts[2] === "edit-workspace") {
      const response = await nativeJournalEditReadback(request, holdingSlug, parts[1]);
      if (response) return response;
      throw new ApiError(404, "NOT_FOUND", "Journal not found.");
    }
    if (parts.length === 3 && parts[0] === "journals" && parts[2] === "create-workspace") {
      const response = await nativeJournalCreateReadback(request, holdingSlug, parts[1]);
      if (response) return response;
      throw new ApiError(404, "NOT_FOUND", "Journal not found.");
    }
    if (parts.length === 3 && parts[0] === "journals" && parts[2] === "reversal-workspace") {
      const response = await nativeJournalReverseReadback(request, holdingSlug, parts[1]);
      if (response) return response;
      throw new ApiError(404, "NOT_FOUND", "Journal not found.");
    }
    if (parts.length === 3 && parts[0] === "journals" && parts[2] === "workspace") {
      const actor=requirePermission(await requireWorkContext(holdingSlug),"finance.read");
      const field=await nativeFieldJournalWorkspaceReadback(request,actor,holdingSlug,parts[1]);if(field)return field;
      const response = await nativeJournalPostReadback(request, holdingSlug, parts[1]);
      if (response) return response;
      throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance journal-workspace service is unavailable.");
    }
    const actor = requirePermission(await requireWorkContext(holdingSlug),"finance.read");
    if(parts.length===1&&parts[0]==="bank"){
      const native=await nativeFinanceBankHttpGet(request,actor,holdingSlug);
      if(native)return native;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance bank service is unavailable.");
    }
    const search = new URL(request.url).searchParams;
    if(parts[0]?.startsWith('expense-setup')){
      if(parts[0]!=='expense-setup'||parts.length!==1)throw new ApiError(404,'NOT_FOUND','Expense setup resource not found.');
      if([...search.keys()].length)throw new ApiError(422,'VALIDATION_FAILED','Expense setup uses the current Company without a query selector.');
      // Separate named snapshots each carry their own opaque source context;
      // this transport does not claim a distributed atomic read across them.
      return Response.json(canonicalDestinationLinks({data:{prerequisites:await expensePostingPrerequisites(actor),mapping:await expensePostingSetup(actor)}}),{headers:{'Cache-Control':'private, no-store'}});
    }
    if(parts[0]==="due-drafts"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await financeDueWorkspace(actor)}));
    if(parts[0]==="group-editions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await groupExpansionWorkspace(actor)}));
    if(parts[0]==="group-editions"&&parts.length===3&&parts[2]==="export"){const data=await groupReportEditionExport(actor,parts[1]);return new Response(data.content,{headers:{"Content-Type":"text/csv; charset=utf-8","Content-Disposition":`attachment; filename="${data.filename}"`,"X-Content-SHA256":data.sha256}});}
    if(parts[0]==="instruments"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await instrumentWorkspace(actor)}));
    if(parts[0]==="asset-policies"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await assetPolicyWorkspace(actor)}));
    if(parts[0]==="book-adjustments"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await bookAdjustmentWorkspace(actor)}));
    if(parts[0]==="business-contracts"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await businessContractWorkspace(actor)}));
    if(parts[0]==="company-tools"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await financeCompanyTools(actor)}));
    if(parts[0]==="bank-match-groups"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await bankAutomationWorkspace(actor,{bankCursor:search.get("bankCursor")??undefined,cashCursor:search.get("cashCursor")??undefined,groupCursor:search.get("groupCursor")??undefined,chart:search.get("chart")??undefined,q:search.get("q")??undefined,cashQuery:search.get("cashQuery")??undefined})}));
    if(parts[0]==="collection-cases"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await collectionWorkspace(actor,search.get("asOf")??new Date().toISOString().slice(0,10),{invoiceCursor:search.get("invoiceCursor")??undefined,caseCursor:search.get("caseCursor")??undefined,q:search.get("q")??undefined})}));
    if(parts[0]==="cash-forecast"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await cashDueForecast(actor,{chartId:search.get("chartId")??"",asOf:search.get("asOf")??new Date().toISOString().slice(0,10)})}));
    if(parts.length===1&&parts[0]==="book-mappings")return Response.json(canonicalDestinationLinks({data:await financeBookWorkspace(actor)}));
    if(parts.length===1&&parts[0]==="planning")return Response.json(canonicalDestinationLinks({data:await financePlanningWorkspace(actor,search.get("chartId")??"")}));
    if(parts.length===3&&parts[0]==="budget-revisions"&&parts[2]==="actuals")return Response.json(canonicalDestinationLinks({data:await budgetActuals(actor,parts[1])}));
    if(parts.length===3&&parts[0]==="report-snapshots"&&parts[2]==="export"){const exported=await exportFinancialReport(actor,parts[1]);return new Response(exported.content,{headers:{"Content-Type":"text/csv; charset=utf-8","Content-Disposition":'attachment; filename="financial-report.csv"',"Cache-Control":"private, no-store","X-Content-SHA256":exported.sha256}});}
    if((parts[0]==="statement-packages"||parts[0]==="year-closings")&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await reportingWorkspace(actor,search.get("chartId")??"")}));
    if(parts[0]==="statement-packages"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await statementPackageDetail(actor,parts[1])}));
    if(parts[0]==="statement-packages"&&parts.length===3&&parts[2]==="export"){
      const exported=await statementPackageExport(actor,parts[1]);
      return new Response(exported.content,{headers:{"Content-Type":"text/html; charset=utf-8","Content-Disposition":`attachment; filename="financial-statements-edition-${exported.edition}.html"`,"Cache-Control":"private, no-store","X-Content-Type-Options":"nosniff","X-Content-SHA256":exported.sha256}});
    }
    if(parts[0]==="assets"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await assetPage(actor)}));
    if(parts[0]==="assets"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await assetDetail(actor,parts[1])}));
    if(parts[0]==="ai"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await financeAiWorkspace((await holdingResources(actor.holdingId)).write,actor,await runtimeEnv())}));
    if(parts[0]==="accounting-profiles")return Response.json(canonicalDestinationLinks({data:await accountingProfiles(actor)}));
    if(parts[0]==="financial-events")return Response.json(canonicalDestinationLinks({data:await financialEvents(actor,{chartId:search.get("chartId")??"",startDate:search.get("startDate")??undefined,endDate:search.get("endDate")??undefined})}));
    if(parts[0]==="tax-identities"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await taxIdentityWorkspace(actor)}));
    if(parts[0]==="withholding-months"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await withholdingMonthlyWorkspace(actor)}));
    if(parts[0]==="withholding-months"&&parts.length===3&&parts[2]==="export"){
      const exported=await withholdingPackageExport(actor,parts[1]);return new Response(exported.content,{headers:{"Content-Type":"text/csv; charset=utf-8","Content-Disposition":`attachment; filename="${exported.formKind}-${exported.month}-manual-workpaper.csv"`,"Cache-Control":"private, no-store","X-Content-Type-Options":"nosniff","X-Content-SHA256":exported.sha256}});
    }
    if(parts[0]==="withholding"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await withholdingWorkspace(actor,search.get("paymentId")??undefined)}));
    if(parts[0]==="thai-documents"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await thaiDocumentDetail(actor,parts[1])}));
    if(parts[0]==="thai-documents"&&parts.length===3&&parts[2]==="export"){
      const exported=await thaiDocumentExport(actor,parts[1]);return new Response(exported.content,{headers:{"Content-Type":"text/html; charset=utf-8","Content-Disposition":`attachment; filename="${exported.filename}"`,"Cache-Control":"private, no-store","X-Content-Type-Options":"nosniff","X-Content-SHA256":exported.sha256}});
    }
    if(parts[0]==="tax-register"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await vatWorkspace(actor,{chartId:search.get("chartId")??undefined,filingMonth:search.get("filingMonth")??undefined})}));
    if(parts[0]==="tax-entries"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await taxEntryDetail(actor,parts[1])}));
    if(parts[0]==="vat-corrections"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await vatCorrectionDetail(actor,parts[1])}));
    if(parts[0]==="vat-packages"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await vatPackageDetail(actor,parts[1])}));
    if(parts[0]==="vat-packages"&&parts.length===3&&parts[2]==="export"){
      const exported=await vatPackageExport(actor,parts[1]);
      return new Response(exported.content,{headers:{"Content-Type":"text/csv; charset=utf-8","Content-Disposition":`attachment; filename="${exported.filename}"`,"Cache-Control":"private, no-store","X-Content-Type-Options":"nosniff"}});
    }
    if (parts[0] === "charts") {
      // GET charts/{id}/accounts arm deleted (N325 prep): gateway pin GET finance/charts/{id}/accounts owns it
      // (finance_journal_read_router, unconditional PDA merge); Rust data is {chart,accounts,periods}, not the former TS array unwrap.
      if (parts[1] && parts[2] === "accounts") throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");
      return Response.json(canonicalDestinationLinks({ data: await financeChartListNative(actor) }));
    }
    if(parts[0]==="supplier-batches"&&parts.length===3&&parts[2]==="export"){const native=await nativeSupplierBatchExportRecovery(request,holdingSlug,parts[1]);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-batch export recovery service is unavailable.");}
    if(parts[0]==="supplier-batches")return Response.json(canonicalDestinationLinks({data:parts[1]?await supplierBatchWorkspace(actor,parts[1]):await listSupplierBatches(actor)}));
    if(parts[0]==="refund-instructions"&&parts.length===3&&parts[2]==="export")return Response.json(canonicalDestinationLinks({data:await recoverRefundExport(actor,parts[1])}));
    if(parts[0]==="refunds")return Response.json(canonicalDestinationLinks({data:parts[1]?await refundWorkspace(actor,parts[1]):await listRefunds(actor)}));
    if(parts[0]==="periods"&&parts.length===3&&parts[2]==="workspace"){
      const native=await nativePeriodCloseWorkspace(request,actor,holdingSlug,parts[1]);
      if(native)return native;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance period-close workspace service is unavailable.");
    }
    if (parts[0] === "periods") return Response.json(canonicalDestinationLinks({ data: await listPeriods(actor) }));
    if (parts[0] === "project-cost-allocations") {
      const projectId = search.get("projectId");
      if (!projectId) throw new ApiError(422, "PROJECT_ID_REQUIRED", "Select a project for project cost allocations.");
      return Response.json(canonicalDestinationLinks({ data: await listProjectCostAllocations(actor, projectId) }));
    }
    if (parts[0] === "invoices") {
      if(parts[1])return nativeServiceInvoiceReadback(request,actor,holdingSlug,parts[1]);
      // List arm deleted (N141): gateway pin owns GET finance/invoices (paged contract).
    }
    if(parts[0]==="payables"&&parts.length===2)return nativeSupplierBillDetail(request,actor,holdingSlug,parts[1]);
    if (parts[0] === "payments") {
      if(parts[1])return nativeServicePaymentReadback(request,actor,holdingSlug,parts[1]);
      // List arm deleted (N222 parity-OK, OCW936 pin): gateway pin owns GET finance/payments (Rust payments_list_http); fail closed here.
      throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");
    }
    if (parts[0] === "trial-balance" || parts[0] === "statements") {
      // Arms deleted (84133740bf, OCW936 pin): gateway pins own GET finance/trial-balance and GET finance/statements (Rust finance_report_http); fail closed here.
      throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");
    }
    if (parts[0] === "aging") { const kind = search.get("kind"); if (kind !== "payable" && kind !== "receivable") throw new ApiError(422, "INVALID_AGING_KIND", "kind must be payable or receivable."); const rows = await nativeFinanceAging(actor, kind, search.get("asOf") ?? new Date().toISOString().slice(0, 10), search.get("chartId") ?? undefined); if (!rows) throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance aging service is unavailable."); return Response.json(canonicalDestinationLinks({ data: rows })); }
    if(parts[0]==="engines")return Response.json(canonicalDestinationLinks({data:await financeEngineWorkspace(actor)}));
    if(parts[0]==="intercompany")return Response.json(canonicalDestinationLinks({data:await intercompanyWorkspace(actor)}));
    if(parts[0]==="group-entities")return Response.json(canonicalDestinationLinks({data:await intercompanyWorkspace(actor)}));
    if(parts[0]==="consolidation-runs")return Response.json(canonicalDestinationLinks({data:await consolidationRunWorkspace(actor)}));
    if(parts[0]==="accrual-schedules")return Response.json(canonicalDestinationLinks({data:await accrualSchedulePage(actor)}));
    if(parts[0]==="calculation-runs"&&parts[1])return Response.json(canonicalDestinationLinks({data:await calculationRunDetail(actor,parts[1])}));
    throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");
  } catch (error) { return errorResponse(nativeReadError(error) ?? error); }
}

export async function POST(request: Request, context: FinanceRouteContext) {
  try {
    const origin=request.headers.get("origin");if(origin&&origin!==requestPublicOrigin(request))throw new ApiError(403,"ORIGIN_FORBIDDEN","Use the application origin.");
    const { holdingSlug, path } = await context.params;
    const parts = segments(path);
    // Journal write arms deleted (N188): gateway pins own POST finance/journals* (finance-field-write mounts).
    if (parts.length === 3 && parts[0] === "invoices" && parts[2] === "post") {
      const response = await nativeServiceInvoicePost(request, holdingSlug, parts[1]);
      if (response) return response;
      throw new ApiError(503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance service-invoice post service is unavailable.");
    }
    if(parts.length===3&&parts[0]==="invoices"&&parts[2]==="confirm-no-charge")return nativeServiceNoCharge(request,holdingSlug,parts[1]);
    if(parts.length===2&&parts[0]==="invoices"){
      const response=await nativeSalesInvoiceEdit(request.clone(),holdingSlug,parts[1]);
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance sales-invoice edit service is unavailable.");
    }
    if(parts.length===3&&parts[0]==="invoices"&&parts[2]==="void"){
      const response=await nativeSalesInvoiceVoid(request.clone(),holdingSlug,parts[1]);
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance sales-invoice void service is unavailable.");
    }
    // Payables P1-P4 arms deleted (N184/N157): gateway pins own the routes (Rust mounts).
    if(parts.length===3&&parts[0]==="periods"&&["begin-close","cancel-close","close","reopen"].includes(parts[2])){
      const response=await nativePeriodClose(request.clone(),holdingSlug,parts[1],parts[2] as "begin-close"|"cancel-close"|"close"|"reopen");
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance period-close service is unavailable.");
    }
    if(parts.length===3&&parts[0]==="revenue-obligations"&&parts[2]==="recognize"){
      const response=await nativeRevenueRecognition(request.clone(),holdingSlug,parts[1]);
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance revenue-recognition service is unavailable.");
    }
    if(parts.length===1&&parts[0]==="due-drafts"){
      const response=await nativeDueDraftSchedule(request.clone(),holdingSlug);
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance due-draft schedule service is unavailable.");
    }
    if(parts.length===3&&parts[0]==="due-drafts"&&["retry","cancel"].includes(parts[2])){
      const response=await nativeDueDraftDecide(request.clone(),holdingSlug,parts[1],parts[2] as "retry"|"cancel");
      if(response)return response;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance due-draft decision service is unavailable.");
    }
    const actor = requirePermission(await requireWorkContext(holdingSlug),"finance.read");
    if(parts[0]==="opening-balances"&&(parts[1]==="preview"||parts[1]==="import")){
      const native=await nativeOpeningBalance(request.clone(),holdingSlug,parts[1]);
      if(native)return native;
      throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance opening-balance service is unavailable.");
    }
    const rawPayment=isNativeServicePaymentRequest(parts)?request.clone():null;
    const rawBank=parts[0]==="bank"?request.clone():null;
    const input = await body(request).catch(error=>{void rawPayment?.body?.cancel().catch(()=>undefined);void rawBank?.body?.cancel().catch(()=>undefined);throw error;});
    if(rawBank){try{const native=await nativeFinanceBankCommand(rawBank,actor,holdingSlug,parts,input);if(native)return native;
      if(parts[0]==="bank"&&parts[1]==="statements"&&parts[2]==="import"){
        if(typeof input==="object"&&input!==null&&typeof (input as Record<string,unknown>).settlementPaymentId==="string")throw new ApiError(422,"SERVICE_PAYMENT_BANK_SOURCE_INVALID","Import one exact bank receipt for the released Service payment's account, currency, date and amount.");
        throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance bank import service is unavailable.");
      }
      if(parts[0]==="bank"&&parts[1]==="transactions"&&parts[3]==="reconcile"&&parts.length===4)throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance bank reconciliation service is unavailable.");
    }finally{void rawBank.body?.cancel().catch(()=>undefined);}}
    if(rawPayment){try{const native=await nativeServicePaymentCommand(rawPayment,actor,holdingSlug,parts,input);if(native)return native;}finally{void rawPayment.body?.cancel().catch(()=>undefined);}}
    // Charts write arms deleted (N249): gateway pins own POST finance/charts* (finance_journal_read_router, PDA merge unconditional). GET charts list + GET charts/{id}/accounts arms retained (see N249 REPORT).
    if(parts[0]==="periods"&&parts.length===1){const native=await nativeFinanceSetupCommand(request,holdingSlug,{kind:"period",input:input as Record<string,unknown>});if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance period-create service is unavailable.");}
    if(parts[0]?.startsWith('expense-setup')){
      if(parts[0]!=='expense-setup'||parts.length!==2)throw new ApiError(404,'NOT_FOUND','Expense setup resource not found.');
      const key=needCommand(request);
      const result=parts[1]==='charts'?await createExpensePostingChart(actor,expensePostingChartSchema.parse(input),key):parts[1]==='accounts'?await createExpensePostingAccount(actor,expensePostingAccountSchema.parse(input),key):parts[1]==='periods'?await createExpensePostingPeriod(actor,expensePostingPeriodSchema.parse(input),key):parts[1]==='rates'?await confirmExpensePostingRate(actor,expensePostingRateSchema.parse(input),key):parts[1]==='confirmations'?await expensePostingPrerequisiteConfirmation(actor,expensePostingPrerequisiteConfirmationSchema.parse(input),key):parts[1]==='mapping'?await initializeExpensePostingSetup(actor,expensePostingSetupSchema.parse(input),key):null;
      if(!result)throw new ApiError(404,'NOT_FOUND','Expense setup resource not found.');
      return Response.json(canonicalDestinationLinks({data:result}),{status:parts[1]==='confirmations'?200:201,headers:{'Cache-Control':'private, no-store'}});
    }
    if(parts[0]==="zero-usage-bills"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideNoChargeBilling(actor,parts[1],businessDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="instruments"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareInstrument(actor,instrumentEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="instruments"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideInstrument(actor,parts[1],instrumentDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="instruments"&&parts.length===3&&parts[2]==="runs")return Response.json(canonicalDestinationLinks({data:await prepareInstrumentRun(actor,parts[1],instrumentRunSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="instrument-runs"&&parts.length===3&&["post","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideInstrumentRun(actor,parts[1],instrumentDecisionSchema.parse(input),parts[2] as "post"|"reject",needCommand(request))}));
    if(parts[0]==="instrument-runs"&&parts.length===3&&parts[2]==="reverse")return Response.json(canonicalDestinationLinks({data:await reverseInstrumentRun(actor,parts[1],instrumentReversalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="asset-policies"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareAssetPolicy(actor,assetPolicySchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="asset-policies"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideAssetPolicy(actor,parts[1],assetPolicyDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="asset-policies"&&parts.length===3&&parts[2]==="runs")return Response.json(canonicalDestinationLinks({data:await prepareAssetPolicyRun(actor,parts[1],assetPolicyRunSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="asset-policy-runs"&&parts.length===3&&["post","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideAssetPolicyRun(actor,parts[1],assetPolicyDecisionSchema.parse(input),parts[2] as "post"|"reject",needCommand(request))}));
    if(parts[0]==="asset-policy-runs"&&parts.length===3&&parts[2]==="reverse")return Response.json(canonicalDestinationLinks({data:await reverseAssetPolicyRun(actor,parts[1],assetPolicyReversalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="book-adjustments"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareBookAdjustment(actor,bookAdjustmentSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="book-adjustments"&&parts.length===3&&["post","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideBookAdjustment(actor,parts[1],financeReviewSchema.parse(input),parts[2] as "post"|"reject",needCommand(request))}));
    if(parts[0]==="book-adjustments"&&parts.length===3&&parts[2]==="reverse")return Response.json(canonicalDestinationLinks({data:await reverseBookAdjustment(actor,parts[1],bookAdjustmentReversalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="business-contracts"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareBusinessContract(actor,businessContractSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="business-contracts"&&parts.length===3&&["approve","reject","cancel"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideBusinessContract(actor,parts[1],businessDecisionSchema.parse(input),parts[2] as "approve"|"reject"|"cancel",needCommand(request))}));
    if(parts[0]==="business-contracts"&&parts.length===3&&parts[2]==="bill")return Response.json(canonicalDestinationLinks({data:await prepareBusinessBilling(actor,parts[1],businessBillingSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="business-bills"&&parts.length===3&&parts[2]==="corrections")return Response.json(canonicalDestinationLinks({data:await prepareBillingCorrection(actor,parts[1],billingCorrectionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="billing-corrections"&&parts.length===3&&['post','reject'].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideBillingCorrection(actor,parts[1],billingCorrectionDecisionSchema.parse(input),parts[2] as 'post'|'reject',needCommand(request))}));
    if(parts[0]==="business-bills"&&parts.length===3&&parts[2]==="revisions")return Response.json(canonicalDestinationLinks({data:await prepareBusinessBillingRevision(actor,parts[1],billingRevisionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="recognition-plans"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareRecognitionRun(actor,recognitionRunSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="recognition-plans"&&parts.length===3&&["post","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideRecognitionRun(actor,parts[1],businessDecisionSchema.parse(input),parts[2] as "post"|"reject",needCommand(request))}));
    if(parts[0]==="recognition-plans"&&parts.length===3&&parts[2]==="reverse")return Response.json(canonicalDestinationLinks({data:await reverseRecognitionRun(actor,parts[1],recognitionReversalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="company-tools"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await setFinanceCompanyTool(actor,financeToolSchema.parse(input),needCommand(request))}));
    if(parts[0]==="group-editions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareGroupReportEdition(actor,groupReportEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="group-editions"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideGroupReportEdition(actor,parts[1],groupReportDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="ownership-editions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareOwnershipEdition(actor,ownershipEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="ownership-editions"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideOwnershipEdition(actor,parts[1],groupEvidenceDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="acquisition-editions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareAcquisitionEdition(actor,acquisitionEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="acquisition-editions"&&parts.length===3&&["approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideAcquisitionEdition(actor,parts[1],groupEvidenceDecisionSchema.parse(input),parts[2] as "approve"|"reject",needCommand(request))}));
    if(parts[0]==="intercompany-pairs"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareIntercompanyPair(actor,intercompanyPairSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="intercompany-pairs"&&parts.length===3&&["confirm","reverse","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideIntercompanyPair(actor,parts[1],intercompanyPairDecisionSchema.parse(input),parts[2] as "confirm"|"reverse"|"reject",needCommand(request))}));
    if(parts[0]==="bank-csv-mappings"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await createBankCsvMapping(actor,bankCsvMappingSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="bank-csv-imports"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await importMappedBankCsv(actor,bankCsvImportSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="bank-match-groups"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await proposeBankMatchGroup(actor,bankMatchGroupSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="bank-match-groups"&&parts.length===3&&["confirm","reverse","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideBankMatchGroup(actor,parts[1],financeReviewSchema.parse(input),parts[2] as "confirm"|"reverse"|"reject",needCommand(request))}));
    if(parts[0]==="collection-cases"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareCollectionCase(actor,collectionCaseSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="collection-cases"&&parts.length===3&&parts[2]==="revise")return Response.json(canonicalDestinationLinks({data:await reviseCollectionCase(actor,parts[1],reviseCollectionCaseSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="collection-cases"&&parts.length===3&&["approve","cancel","test-deliver"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideCollectionCase(actor,parts[1],financeReviewSchema.parse(input),parts[2] as "approve"|"cancel"|"test-deliver",needCommand(request))}));
    if(parts[0]==="budget-revisions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareBudgetEdition(actor,budgetEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="budget-revisions"&&parts.length===2&&parts[1]==="import")return Response.json(canonicalDestinationLinks({data:await importBudgetCsv(actor,z.object({chartId:z.string().min(1),name:z.string().min(1),year:z.number().int(),csv:z.string().max(5_000_000),parentId:z.string().optional(),expectedVersion:z.number().int().positive().optional()}).parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="forecasts"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareForecastEdition(actor,forecastEditionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="report-definitions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareFinancialReport(actor,financialReportSchema.parse(input),needCommand(request))}),{status:201});
    if(["budget-revisions","forecasts","report-definitions"].includes(parts[0])&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await decideFinancePlan(actor,parts[1],financeReviewSchema.parse(input),parts[2],needCommand(request))}));
    if(parts[0]==="report-definitions"&&parts.length===3&&parts[2]==="snapshot")return Response.json(canonicalDestinationLinks({data:await snapshotFinancialReport(actor,parts[1],z.object({startDate:z.string().date(),endDate:z.string().date()}).parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="dimensions"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await createFinanceDimension(actor,dimensionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="book-mappings"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareBookRule(actor,bookRuleSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="book-mappings"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await decideBookRule(actor,parts[1],financeReviewSchema.parse(input),parts[2],needCommand(request))}));
    if(parts[0]==="tax-identities"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareTaxIdentity(actor,taxIdentitySchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="tax-identities"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await prepareTaxIdentity(actor,taxIdentitySchema.parse(input),needCommand(request),parts[1])}));
    if(parts[0]==="tax-identities"&&parts.length===3&&parts[2]==="decide")return Response.json(canonicalDestinationLinks({data:await decideTaxIdentity(actor,parts[1],taxIdentityDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="withholding-months"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareWithholdingPackage(actor,withholdingPackageSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="withholding-months"&&parts.length===3&&parts[2]==="decide")return Response.json(canonicalDestinationLinks({data:await decideWithholdingPackage(actor,parts[1],withholdingPackageDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="withholding-months"&&parts.length===3&&parts[2]==="remit")return Response.json(canonicalDestinationLinks({data:await remitWithholdingPackage(actor,parts[1],withholdingRemittanceSchema.parse(input),needCommand(request))}));
    if(parts[0]==="withholding-remittances"&&parts.length===3&&parts[2]==="reverse")return Response.json(canonicalDestinationLinks({data:await reverseWithholdingRemittance(actor,parts[1],withholdingRemittanceReversalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="withholding"&&parts.length===3&&parts[2]==="decide")return Response.json(canonicalDestinationLinks({data:await decideWithholdingAssessment(actor,parts[1],withholdingDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="invoices"&&parts.length===3&&parts[2]==="issue-thai-tax-invoice")return Response.json(canonicalDestinationLinks({data:await issueThaiTaxInvoice(actor,parts[1],thaiInvoiceIssueSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="thai-documents"&&parts.length===3&&parts[2]==="changes")return Response.json(canonicalDestinationLinks({data:await prepareThaiDocumentChange(actor,parts[1],thaiDocumentChangeSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="thai-document-changes"&&parts.length===3&&parts[2]==="decide")return Response.json(canonicalDestinationLinks({data:await decideThaiDocumentChange(actor,parts[1],thaiDocumentDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="statement-packages"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareStatementPackage(actor,statementPackageSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="statement-packages"&&parts.length===3&&["issue","reject","cancel"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideStatementPackage(actor,parts[1],parts[2] as "issue"|"reject"|"cancel",reportingDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="year-closings"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareYearClosing(actor,yearClosingSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="year-closings"&&parts.length===3&&["post","reject","cancel"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideYearClosing(actor,parts[1],parts[2] as "post"|"reject"|"cancel",reportingDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="ai") {
      const {write}=await holdingResources(actor.holdingId),env=await runtimeEnv(),key=needCommand(request);
      if(parts.length===2&&parts[1]==="policy")return Response.json(canonicalDestinationLinks({data:await saveFinanceAiPolicy(write,actor,env,input,key)}));
      if(parts.length===2&&parts[1]==="prepare")return Response.json(canonicalDestinationLinks({data:await queueFinanceAi(write,actor,env,input,key)}),{status:202});
      if(parts.length===3&&parts[2]==="dismiss")return Response.json(canonicalDestinationLinks({data:await dismissFinanceAi(write,actor,parts[1],financeAiDecisionSchema.parse(input),key)}));
      if(parts.length===3&&parts[2]==="apply-draft")return Response.json(canonicalDestinationLinks({data:await applyFinanceAiDraft(write,actor,parts[1],input,key)}));
      throw new ApiError(404,"NOT_FOUND","Finance AI action not found.");
    }
    if(parts[0]==="accounting-profiles"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareAccountingProfile(actor,accountingProfileSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="accounting-profiles"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await decideAccountingProfile(actor,parts[1],parts[2],accountingProfileDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="tax-entries"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareVatEntry(actor,vatEntrySchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="tax-entries"&&parts.length===3&&parts[2]==="corrections")return Response.json(canonicalDestinationLinks({data:await prepareVatCorrection(actor,parts[1],vatCorrectionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="vat-corrections"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await reviewVatCorrection(actor,parts[1],parts[2],taxReviewSchema.parse(input),needCommand(request))}));
    if(parts[0]==="tax-entries"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await reviewVatEntry(actor,parts[1],parts[2],taxReviewSchema.parse(input),needCommand(request))}));
    if(parts[0]==="vat-packages"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareVatPackage(actor,vatPackageSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="vat-packages"&&parts.length===3){
      if(parts[2]==="approve")return Response.json(canonicalDestinationLinks({data:await approveVatPackage(actor,parts[1],taxReviewSchema.parse(input),needCommand(request))}));
      if(parts[2]==="export")return Response.json(canonicalDestinationLinks({data:await exportVatWorkpaper(actor,parts[1],taxReviewSchema.parse(input),needCommand(request))}));
      if(parts[2]==="file")return Response.json(canonicalDestinationLinks({data:await recordVatFiling(actor,parts[1],vatFilingSchema.parse(input),needCommand(request))}));
      if(parts[2]==="supersede")return Response.json(canonicalDestinationLinks({data:await supersedeVatPackage(actor,parts[1],taxReviewSchema.parse(input),needCommand(request))}));
    }
    if(parts[0]==="project-cost-allocations"&&parts.length===1){const parsed=projectCostAllocationSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Invalid project cost allocation.");const data=await nativeProjectCommand(request,holdingSlug,{operation:"cost-allocation.create",projectId:parsed.data.projectId,key:needCommand(request),body:parsed.data,branchSlug:actor.scope.kind==='holding'?undefined:actor.scope.branchSlug,departmentSlug:actor.scope.kind==='department'?actor.scope.departmentSlug:undefined});return Response.json(canonicalDestinationLinks({data}),{status:201});}
    if(parts[0]==="project-cost-allocations"&&parts.length===3&&parts[2]==="review"){const parsed=projectCostAllocationDecisionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Project cost review evidence is required.");const key=needCommand(request);const data=await nativeProjectCommand(request,holdingSlug,{operation:"cost-allocation.review",recordId:parts[1],key,body:parsed.data,branchSlug:actor.scope.kind==='holding'?undefined:actor.scope.branchSlug,departmentSlug:actor.scope.kind==='department'?actor.scope.departmentSlug:undefined});return Response.json(canonicalDestinationLinks({data}));}
    if(parts[0]==="calculation-runs"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await createCalculationRun(actor,calculationRunSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="calculation-runs"&&parts.length===3&&["review","approve","reject"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideCalculationRun(actor,parts[1],calculationDecisionSchema.parse(input),parts[2] as "review"|"approve"|"reject",needCommand(request))}));
    if(parts[0]==="intercompany"&&parts.length===1){const parsed=intercompanyTransactionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Invalid intercompany transaction.");return Response.json(canonicalDestinationLinks({data:await createIntercompany(actor,parsed.data,needCommand(request))}),{status:201});}
    if(parts[0]==="intercompany"&&parts.length===3&&["match","settle","eliminate"].includes(parts[2])){const parsed=intercompanyDecisionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Intercompany decision evidence is required.");return Response.json(canonicalDestinationLinks({data:await decideIntercompany(actor,parts[1],parts[2] as "match"|"settle"|"eliminate",parsed.data,needCommand(request))}));}
    if(parts[0]==="group-entities"&&parts.length===1){const parsed=groupEntitySchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Group entity details are invalid.");return Response.json(canonicalDestinationLinks({data:await createGroupEntity(actor,parsed.data,needCommand(request))}),{status:201});}
    if(parts[0]==="consolidation-runs"&&parts.length===3&&parts[2]==="eliminations"){const parsed=consolidationEliminationSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Consolidation elimination details are invalid.");return Response.json(canonicalDestinationLinks({data:await createConsolidationElimination(actor,parts[1],parsed.data,needCommand(request))}),{status:201});}
    if(parts[0]==="consolidation-eliminations"&&parts.length===3&&["approve","post"].includes(parts[2])){const parsed=consolidationEliminationDecisionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Consolidation elimination decision evidence is required.");return Response.json(canonicalDestinationLinks({data:await decideConsolidationElimination(actor,parts[1],parts[2] as "approve"|"post",parsed.data,needCommand(request))}));}
    if(parts[0]==="consolidation-runs"&&parts.length===1){const parsed=consolidationRunSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Consolidation run details are invalid.");return Response.json(canonicalDestinationLinks({data:await createConsolidationRun(actor,parsed.data,needCommand(request))}),{status:201});}
    if(parts[0]==="consolidation-runs"&&parts.length===3&&["review","approve","publish"].includes(parts[2])){const parsed=consolidationDecisionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Consolidation decision evidence is required.");return Response.json(canonicalDestinationLinks({data:await decideConsolidationRun(actor,parts[1],parts[2] as "review"|"approve"|"publish",parsed.data,needCommand(request))}));}
    if(parts[0]==="accrual-schedules"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await createAccrualSchedule(actor,accrualScheduleSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="accrual-schedules"&&parts.length===3&&["approve","cancel"].includes(parts[2]))return Response.json(canonicalDestinationLinks({data:await decideAccrualSchedule(actor,parts[1],accrualScheduleDecisionSchema.parse(input),parts[2] as "approve"|"cancel",needCommand(request))}));
    if(parts[0]==="accrual-schedules"&&parts.length===3&&parts[2]==="prepare")return Response.json(canonicalDestinationLinks({data:await prepareAccrualRun(actor,parts[1],needCommand(request))}),{status:201});
    if(parts[0]==="accrual-runs"&&parts.length===3&&parts[2]==="post")return Response.json(canonicalDestinationLinks({data:await postAccrualRun(actor,parts[1],accrualRunPostSchema.parse(input),needCommand(request))}));
    if(parts[0]==="fx-revaluations"&&parts.length===1)return Response.json(canonicalDestinationLinks({data:await prepareFxRevaluation(actor,prepareFxRevaluationSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="fx-revaluations"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="reject"))return Response.json(canonicalDestinationLinks({data:await decideFxRevaluation(actor,parts[1],decideFxRevaluationSchema.parse(input),parts[2],needCommand(request))}));
    if(parts[0]==="periods"&&parts.length===3&&parts[2]==="close-checks")return Response.json(canonicalDestinationLinks({data:await snapshotCloseChecks(actor,parts[1],needCommand(request))}));
    if(parts[0]==="supplier-batches"&&parts.length===1){const parsed=supplierBatchSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Invalid supplier batch.");const native=await nativeSupplierBatchCreate(request,holdingSlug);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-batch service is unavailable.");}
    if(parts[0]==="supplier-batches"&&parts.length===3&&(parts[2]==="approve"||parts[2]==="cancel")){const parsed=supplierDecisionSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Supplier decision evidence is required.");const native=await nativeSupplierBatchDecision(request,holdingSlug,parts[1],parts[2]);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-batch decision service is unavailable.");}
    if(parts[0]==="supplier-batches"&&parts.length===3&&parts[2]==="export"){const parsed=supplierExportSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Review the current supplier batch version.");const native=await nativeSupplierBatchExport(request,holdingSlug,parts[1]);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-batch export service is unavailable.");}
    if(parts[0]==="supplier-instructions"&&parts.length===3&&parts[2]==="result"){const parsed=supplierResultSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Supplier bank result evidence is required.");const native=await nativeSupplierInstructionResult(request,holdingSlug,parts[1],parsed.data);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-bank-result service is unavailable.");}
    if(parts[0]==="supplier-instructions"&&parts.length===3&&parts[2]==="confirm"){const parsed=supplierConfirmSchema.safeParse(input);if(!parsed.success)throw new ApiError(422,"VALIDATION_FAILED",parsed.error.issues[0]?.message??"Supplier payment confirmation evidence is required.");const native=await nativeSupplierInstructionConfirm(request,holdingSlug,parts[1]);if(native)return native;throw new ApiError(503,"NATIVE_FINANCE_UNAVAILABLE","The native Finance supplier-payment confirmation service is unavailable.");}
    if(parts[0]==="refunds"&&parts.length===3&&parts[2]==="approve")return Response.json(canonicalDestinationLinks({data:await approveRefund(actor,parts[1],refundApprovalSchema.parse(input),needCommand(request))}));
    if(parts[0]==="refunds"&&parts.length===3&&parts[2]==="instructions")return Response.json(canonicalDestinationLinks({data:await prepareRefundInstruction(actor,parts[1],refundInstructionSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="refund-instructions"&&parts.length===2&&parts[1]==="export")return Response.json(canonicalDestinationLinks({data:await exportRefundInstructions(actor,refundExportSchema.parse(input),needCommand(request))}));
    if(parts[0]==="refund-instructions"&&parts.length===3&&parts[2]==="bank-evidence")return Response.json(canonicalDestinationLinks({data:await importRefundBankEvidence(actor,parts[1],refundBankEvidenceSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="refund-instructions"&&parts.length===3&&parts[2]==="confirm")return Response.json(canonicalDestinationLinks({data:await confirmRefundInstruction(actor,parts[1],refundConfirmationSchema.parse(input),needCommand(request))}));
    if(parts[0]==="refund-instructions"&&parts.length===3&&parts[2]==="exception")return Response.json(canonicalDestinationLinks({data:await recordRefundException(actor,parts[1],refundExceptionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="setup"&&parts[1]==="starter"&&parts.length===2)return Response.json(canonicalDestinationLinks({data:await createFinanceStarter(actor,financeStarterSchema.parse(input),needCommand(request))}),{status:201});
    if (parts[0] === "parties" && parts.length === 1) { const parsed = partySchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", parsed.error.issues[0]?.message ?? "Invalid party."); return Response.json(canonicalDestinationLinks({ data: await createParty(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "invoices" && parts.length === 1) { const parsed = invoiceSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", parsed.error.issues[0]?.message ?? "Invalid invoice."); return Response.json(canonicalDestinationLinks({ data: await createInvoice(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "payments" && parts.length === 1) { const parsed = z.object({ partyId: z.string().optional(), kind: z.enum(["payment", "receipt", "refund"]), paymentNumber: z.string(), paymentDate: z.string().date(), currency: z.string().length(3), amount: z.string(), bankAccount: z.string().optional(), settlementInvoiceId:z.string().min(1).max(128).optional(),correctionPaymentId:z.string().min(1).max(128).optional() }).safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid payment."); return Response.json(canonicalDestinationLinks({ data: await createPayment(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "payments" && parts[1] === "export") { const parsed = z.object({ paymentIds: z.array(z.string()).min(1) }).safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Select released payments."); throw new ApiError(503, "NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE", "This payment action is currently unavailable. Your draft is retained."); }
    if (parts[0] === "tax-codes" && parts.length === 1) { const parsed = taxCodeSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid tax code."); return Response.json(canonicalDestinationLinks({ data: await createTaxCode(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "assets" && parts.length === 1) { const parsed = assetSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid asset."); return Response.json(canonicalDestinationLinks({ data: await createAsset(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if(parts[0]==="assets"&&parts.length===3&&parts[2]==="edit")return Response.json(canonicalDestinationLinks({data:await editAsset(actor,parts[1],assetEditSchema.parse(input),needCommand(request))}));
    if(parts[0]==="assets"&&parts.length===3&&parts[2]==="cancel")return Response.json(canonicalDestinationLinks({data:await cancelDraftAsset(actor,parts[1],assetDecisionSchema.parse(input),needCommand(request))}));
    if(parts[0]==="assets"&&parts.length===3&&parts[2]==="activate")return Response.json(canonicalDestinationLinks({data:await activateAsset(actor,parts[1],assetActivationSchema.parse(input),needCommand(request))}));
    if(parts[0]==="assets"&&parts.length===3&&parts[2]==="depreciate")return Response.json(canonicalDestinationLinks({data:await depreciateAsset(actor,parts[1],assetDepreciationSchema.parse(input),needCommand(request))}));
    if(parts[0]==="assets"&&parts.length===3&&parts[2]==="disposals")return Response.json(canonicalDestinationLinks({data:await prepareAssetDisposal(actor,parts[1],assetDisposalSchema.parse(input),needCommand(request))}),{status:201});
    if(parts[0]==="asset-disposals"&&parts.length===3&&(parts[2]==="post"||parts[2]==="cancel"))return Response.json(canonicalDestinationLinks({data:await decideAssetDisposal(actor,parts[1],parts[2],assetDecisionSchema.parse(input),needCommand(request))}));
    if (parts[0] === "budgets" && parts.length === 1) { const parsed = budgetSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid budget."); return Response.json(canonicalDestinationLinks({ data: await createBudget(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "expenses") throw new ApiError(410,"EXPENSE_API_MOVED","Use the /expenses workflow for employee obligations.");
    if (parts[0] === "leases" && parts.length === 1) { const parsed = leaseSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid lease."); return Response.json(canonicalDestinationLinks({ data: await createLease(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "loans" && parts.length === 1) { const parsed = loanSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid loan."); return Response.json(canonicalDestinationLinks({ data: await createLoan(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "revenue-contracts" && parts.length === 1) { const parsed = revenueContractSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid revenue contract."); return Response.json(canonicalDestinationLinks({ data: await createRevenueContract(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    if (parts[0] === "revenue-obligations" && parts.length === 1) { const parsed = revenueObligationSchema.safeParse(input); if (!parsed.success) throw new ApiError(422, "VALIDATION_FAILED", "Invalid revenue obligation."); return Response.json(canonicalDestinationLinks({ data: await createRevenueObligation(actor, parsed.data, needCommand(request)) }), { status: 201 }); }
    throw new ApiError(404, "NOT_FOUND", "Finance resource not found.");
  } catch (error) { return errorResponse(error); }
}

async function listPeriods(actor: import("@erpx/identity-access-server/public/authorization").WorkContext) {
  const { holdingResources } = await import("../../../../../../../../../runtime/server/src/public/runtime");
  const { write } = await holdingResources(actor.holdingId);
  return financeEntrypointQueries(write).allPeriods(actor.companyId);
}
