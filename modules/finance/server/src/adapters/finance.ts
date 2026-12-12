import {nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst, nativeFinanceReadScalarFirst} from './native-finance-read';
import { nativeFinanceOwnerWrite } from './native-finance-owner-write';
import{confirmedFunctionalFx,journalPreparation,journalStatements}from '@erpx/finance-server/adapters/journal-planning';
import{decimalToMinor}from '@erpx/finance-server/public/money-primitives';
import {resources,financeReadService}from '@erpx/finance-server/adapters/finance-invoice-read';
import {withSupplierReversalMoney,prepareSupplierReversalMoney} from '@erpx/finance-server/adapters/supplier-payment-money';
import {expensePostingChartSchema,expensePostingAccountSchema,expensePostingPeriodSchema,type ExpensePostingChartResult,type ExpensePostingAccountResult,type ExpensePostingPeriodResult} from '@erpx/finance-server/domain/expense-posting-prerequisites';
import {withExpensePostingPrerequisiteCommand} from '@erpx/finance-server/adapters/expense-posting-prerequisites';
import {payrollPostingChartSchema,payrollPostingAccountSchema,payrollPostingPeriodSchema,type PayrollPostingChartResult,type PayrollPostingAccountResult,type PayrollPostingPeriodResult} from '@erpx/finance-server/domain/payroll-posting-prerequisites';
import {withPayrollPostingPrerequisiteCommand} from '@erpx/finance-server/adapters/payroll-posting-prerequisites';
import {withPayrollOtherBankEvidence,payrollOtherBankCommandInput,payrollOtherBankStoredResult,publicPayrollOtherBankResult,type PayrollOtherBankWitness} from '@erpx/finance-server/adapters/payroll-other-bank-evidence';
import type {PayrollOtherBankEvidenceInput} from '@erpx/people-payroll-server/public/payroll-other-remittance-contract';
import {withManufacturingPostingPrerequisiteCommand} from '@erpx/finance-server/adapters/manufacturing-posting-prerequisites';
import {manufacturingPostingChartSchema,manufacturingPostingAccountSchema,manufacturingPostingPeriodSchema} from '@erpx/finance-server/domain/manufacturing-posting-prerequisites';
import {refundBankEvidenceSchema} from '@erpx/finance-server/domain/refund-bank-evidence';
import {withRefundBankEvidenceImport,refundBankEvidenceCommandInput,refundBankEvidenceMarker,refundBankEvidenceStoredResult,publicBankImportResult,type RefundBankEvidenceWitness} from '@erpx/finance-server/adapters/refund-bank-evidence';
import {withSalesReceiptReversal,salesReceiptReversalPurchase} from '@erpx/finance-server/adapters/sales-payment-reversal';
import {withSupplierPaymentCorrection,supplierPaymentCorrectionPurchase,supplierPaymentCorrectionSourceIds} from "@erpx/finance-server/adapters/supplier-payment-corrections";
import {withLegacyPaymentCommand,servicePaymentPurchase} from "@erpx/finance-server/adapters/service-payment-purchases";
import {requireFinanceDocumentHistory,withFinanceDocumentPost} from "@erpx/finance-server/adapters/document-purchases";

import { withFinancePurchasedCommand, requireFinancePurchasedRead, withFinanceConfigurationCommand } from "@erpx/finance-server/adapters/purchase-boundary";
import type {BankImportInput} from "@erpx/finance-server/application/bank";
import { financePackageEnforcementMode } from "@erpx/commercial-server/public/purchase-command-boundary";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import {ensureCustomerReceipt} from '@erpx/finance-server/public/customer-receipt-issue';
import { financeOwnerDecisionEffects } from "@erpx/workflow-server/public/finance-owner-decision-effects";
export type { FinanceRow } from "@erpx/finance-server/domain/finance";
import {financeCommandReceipts} from "@erpx/workflow-server/public/finance-command-receipts";
import {financeCloseCommerceSource} from "@erpx/commerce-server/public/finance-close-source";
import { createFinancePrior } from '@erpx/finance-server/application/access';
import { createFinanceCloseRead } from '@erpx/finance-server/application/close';
import { createFxRevaluation } from '@erpx/finance-server/application/fx-revaluation';
import { createFinanceBank } from '@erpx/finance-server/application/bank';
import { createFinancePayments } from '@erpx/finance-server/application/payments';
import { createInvoiceService } from '@erpx/finance-server/application/invoices';
import { createFinanceConfiguration } from '@erpx/finance-server/application/configuration';
import {withSalesPostingCommand} from '@erpx/finance-server/adapters/sales-posting-setup';
import {salesPostingChartSchema,salesPostingAccountSchema,salesPostingPeriodSchema} from '@erpx/finance-server/domain/sales-posting-setup';
import {withSupplyPostingPrerequisiteCommand} from '@erpx/finance-server/adapters/supply-posting-prerequisites';
import {supplyPostingChartSchema,supplyPostingAccountSchema,supplyPostingPeriodSchema} from '@erpx/finance-server/domain/supply-posting-prerequisites';

import { createJournalSchema, createPeriodSchema, reversePaymentSchema, prepareFxRevaluationSchema, decideFxRevaluationSchema, partySchema, invoiceSchema, invoicePostingSchema, confirmPaymentSchema, taxCodeSchema, budgetSchema, leaseSchema, loanSchema, revenueContractSchema, revenueObligationSchema, type ReportDates, type FinanceRow } from '@erpx/finance-server/domain/finance';
export { createJournalSchema, createChartSchema, createAccountSchema, createPeriodSchema, reversePaymentSchema, reportDateSchema, prepareFxRevaluationSchema, decideFxRevaluationSchema, partySchema, invoiceSchema, invoicePostingSchema, confirmPaymentSchema, taxCodeSchema, budgetSchema, leaseSchema, loanSchema, revenueContractSchema, revenueObligationSchema } from '@erpx/finance-server/domain/finance';
export type { JournalLineInput, ReportDates, CloseReconciliation } from '@erpx/finance-server/domain/finance';

import { calculateVatCloseEvidence } from "@erpx/finance-server/public/finance-tax-register";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";

import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { z } from "zod";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeFinanceCommandCommit,nativeFinanceCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { minorToDecimal } from "@erpx/platform-contracts/money";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";

import {snapshotMoney,snapshotMoneyCarry,snapshotMoneyReversal} from '@erpx/finance-server/public/company-money';
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {nativeInvoicePosting,prepareInvoiceLineRevision} from '@erpx/finance-server/public/finance-invoice-lines';
import { readyPaymentWithholding, prepareWithholdingConsumption, prepareWithholdingReversal } from "@erpx/finance-server/public/finance-withholding";
/** Money crossing an API boundary is a decimal string. Storage uses integer minor units. */

async function confirmedFunctionalFxMicros(write: SqlDatabase, actor: WorkContext, currency: string, baseCurrency: string, date: string) {
    return (await confirmedFunctionalFx(write, actor, currency, baseCurrency, date)).micros;
}
async function legacyMoneySnapshot(write: SqlDatabase, actor: WorkContext, input: {
    sourceType: string;
    sourceId: string;
    amountKind: string;
    transactionDate: string;
    currency: string;
    amountUnits: number;
}): Promise<SqlStatement> {
    // This adapter preserves the original two-decimal ledger meaning. New postings
    // still require a dated company quote and the shared immutable money evidence.
    await requireFinanceMoneyScale(write, actor.companyId, input.currency);
    return (await snapshotMoney(write, actor, { ...input, amountUnits: String(input.amountUnits), currencyScale: 2 })).statement;
}
async function hash(value: unknown) {
    const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(value)));
    return Array.from(new Uint8Array(bytes), b => b.toString(16).padStart(2, "0")).join("");
}
async function priorCommand<Result=Record<string,unknown>>(write:SqlDatabase,actor:WorkContext,id:string,operation:string,input:unknown){return createFinancePrior<Result>({error:(...args)=>new ApiError(...args),receiptRecordId:async key=>(await financeCommandReceipts(write).record(key))?.record_id??null,legacyCommandExists:async key=>!!await nativeFinanceReadFirst('finance_rd_fin_command_exists', [key], write),replay:async(actor,key,operation,id,input)=>replayCommand<Result>(write,actor,key,operation,id,input)})(actor,id,operation,input);}
async function saveCommand<Result extends Record<string,unknown>>(write: SqlDatabase, actor: WorkContext, id: string, operation: string, input: unknown, result: Result, statements: SqlStatement[]) {
    return nativeFinanceCommandCommit(write, actor, id, operation, input, String(result.id ?? result.chartId ?? id), Number(result.version ?? 1), result, statements);
}

async function financeOwnedDatabase(actor: WorkContext, provided?: SqlDatabase, readOnly = false) {
    const { write } = await resources(actor, readOnly);
    if (provided) {
        const owner = write as SqlDatabase & { assertActiveTransaction?: (database: SqlDatabase) => void };
        if (!owner.assertActiveTransaction) throw new ApiError(503, "TRANSACTION_OWNERSHIP_REQUIRED", "Finance requires its owned Holding transaction.");
        owner.assertActiveTransaction(provided);
    }
    return provided ?? write;
}
async function purchasedFinanceRead<Result>(actor: WorkContext, run: (database?: SqlDatabase) => Promise<Result>, capability = "finance.accounting") {
    if (await financePackageEnforcementMode() === "disabled") return run();
    const { write } = await resources(actor, true);
    await requireFinancePurchasedRead(write, actor, capability);
    return run(write);
}
export async function createSupplyPostingChart(actor:WorkContext,raw:unknown,key:string){const request=supplyPostingChartSchema.parse(raw);return withSupplyPostingPrerequisiteCommand(actor,'chart',request,key,tx=>configurationService(tx,request).createChart(actor,request.input,key));}
export async function createSalesPostingChart(actor:WorkContext,raw:unknown,key:string){const request=salesPostingChartSchema.parse(raw);return withSalesPostingCommand(actor,'chart',request,key,tx=>configurationService(tx,request).createChart(actor,request.input,key));}
export async function createSupplyPostingAccount(actor:WorkContext,raw:unknown,key:string){const request=supplyPostingAccountSchema.parse(raw);return withSupplyPostingPrerequisiteCommand(actor,'account',request,key,tx=>configurationService(tx,request).createAccount(actor,request.input,key));}
export async function createSalesPostingAccount(actor:WorkContext,raw:unknown,key:string){const request=salesPostingAccountSchema.parse(raw);return withSalesPostingCommand(actor,'account',request,key,tx=>configurationService(tx,request).createAccount(actor,request.input,key));}
export async function createPeriod(actor: WorkContext, input: z.infer<typeof createPeriodSchema>, id: string) { return withFinanceConfigurationCommand(actor,{key:id,operation:"finance.period.create",purpose:"new-work"},tx=>configurationService(tx).createPeriod(actor,input,id)); }
export async function createSupplyPostingPeriod(actor:WorkContext,raw:unknown,key:string){const request=supplyPostingPeriodSchema.parse(raw);return withSupplyPostingPrerequisiteCommand(actor,'period',request,key,tx=>configurationService(tx,request).createPeriod(actor,request.input,key));}
export async function createSalesPostingPeriod(actor:WorkContext,raw:unknown,key:string){const request=salesPostingPeriodSchema.parse(raw);return withSalesPostingCommand(actor,'period',request,key,tx=>configurationService(tx,request).createPeriod(actor,request.input,key));}

export async function listInvoices(actor: WorkContext, limit = 100) { return purchasedFinanceRead(actor,db=>financeReadService(db).listInvoices(actor,limit)); }
export async function workInvoiceRows(actor: WorkContext, provided?:SqlDatabase) {
    if (await financePackageEnforcementMode() !== "disabled") {
        try { await requireFinancePurchasedRead(provided ?? (await resources(actor,true)).write, actor); }
        catch (error) { if (error instanceof ApiError && error.code === "PACKAGE_REQUIRED") return []; throw error; }
    }
    return financeReadService(provided).workInvoiceRows(actor);
}

export async function listPayments(actor: WorkContext, limit = 100) { return purchasedFinanceRead(actor,db=>financeReadService(db).listPayments(actor,limit),"finance.banking"); }
export async function getPayment(actor: WorkContext, paymentId: string) { const db=(await holdingResources(actor.holdingId)).write,access=await requireFinanceDocumentHistory(db,actor,"payment",paymentId);const sourcePurchase=await servicePaymentPurchase(db,actor,{kind:"payment",id:paymentId})??await supplierPaymentCorrectionPurchase(db,actor,{kind:"payment",id:paymentId})??await salesReceiptReversalPurchase(db,actor,paymentId);const result=await financeReadService(db,!(access.canSettle||sourcePurchase?.settleExisting)).getPayment(actor,paymentId);
 if(sourcePurchase&&access.capability==="finance.service-invoice"){
  const rows=(await nativeFinanceReadAll<{id:string}>('finance_rd_fin5_payment_bank_receipts',[paymentId,actor.companyId],db)).results;const ids=new Set(rows.map(row=>row.id));result.bankTransactions=result.bankTransactions.filter(row=>ids.has(String(row.id)));
 }
 if(sourcePurchase?.capability==="finance.inventory-valuation"&&access.capability==="finance.inventory-valuation"){
  const source=await supplierPaymentCorrectionSourceIds(db,actor,paymentId);result.invoices=result.invoices.filter(row=>row.id===source?.invoiceId);result.bankTransactions=result.bankTransactions.filter(row=>row.id===source?.bankTransactionId);
 }
 if(sourcePurchase?.capability==='finance.sales-posting'&&access.capability==='finance.sales-posting'){result.invoices=[];result.bankTransactions=[];result.fxAccounts=[];}
 return {...result,...(sourcePurchase?{sourcePurchase}:{})}; }
export async function reversePayment(actor: WorkContext, paymentId: string, input: z.infer<typeof reversePaymentSchema>, id: string) {
 const original=()=>withSupplierPaymentCorrection(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.reverse"},tx=>paymentService(tx).reversePayment(actor,paymentId,input,id),()=>withLegacyPaymentCommand(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.reverse",purpose:"settle-existing"},tx=>paymentService(tx).reversePayment(actor,paymentId,input,id)));
 return withSalesReceiptReversal(actor,paymentId,id,tx=>paymentService(tx).reversePayment(actor,paymentId,input,id),()=>withSupplierReversalMoney(actor,paymentId,input,id,database=>withSupplierPaymentCorrection(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.reverse"},()=>paymentService(database).reversePayment(actor,paymentId,input,id),original,database),original));
}
export async function trialBalance(actor: WorkContext, periodId?: string, chartId?: string, dates: ReportDates = {}, options: {
    excludeYearClose?: boolean;
} = {}) { return purchasedFinanceRead(actor,db=>financeReadService(db).trialBalance(actor,periodId,chartId,dates,options)); }
export async function statements(actor: WorkContext, periodId?: string, chartId?: string, dates: ReportDates = {}, provided?:SqlDatabase) { return provided ? financeReadService(provided).statements(actor,periodId,chartId,dates) : purchasedFinanceRead(actor,db=>financeReadService(db).statements(actor,periodId,chartId,dates)); }
export async function calculateCloseReconciliations(write: SqlDatabase, actor: WorkContext, period: FinanceRow) { return closeService(write).calculateCloseReconciliations(actor, period); }
export async function fxRevaluationWorkspace(actor: WorkContext, periodId: string) { return purchasedFinanceRead(actor,db=>fxService(db).fxRevaluationWorkspace(actor,periodId),"finance.close"); }
export async function prepareFxRevaluation(actor: WorkContext, input: z.input<typeof prepareFxRevaluationSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.fx-revaluation.prepare",purpose:"settle-existing",capability:"finance.close"},tx=>fxService(tx).prepareFxRevaluation(actor,input,key)); }
export async function decideFxRevaluation(actor: WorkContext, runId: string, input: z.input<typeof decideFxRevaluationSchema>, decision: "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.fx-revaluation.${decision}`,purpose:"settle-existing",capability:"finance.close"},tx=>fxService(tx).decideFxRevaluation(actor,runId,input,decision,key)); }
export async function createParty(actor: WorkContext, input: z.infer<typeof partySchema>, id: string) { return withFinanceConfigurationCommand(actor,{key:id,operation:"finance.party.create",purpose:"new-work"},tx=>configurationService(tx).createParty(actor,input,id)); }
export async function createInvoice(actor: WorkContext, input: z.input<typeof invoiceSchema>, id: string, existingId?: string, ownedTransaction?: SqlDatabase) { return ownedTransaction ? invoiceService(ownedTransaction).createInvoice(actor,input,id,existingId) : withFinancePurchasedCommand(actor,{key:id,operation:existingId?"finance.invoice.update":"finance.invoice.create",purpose:"new-work"},tx=>invoiceService(tx).createInvoice(actor,input,id,existingId)); }
export async function voidDraftInvoice(actor: WorkContext, invoiceId: string, expectedVersion: number, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.invoice.void",purpose:"settle-existing"},tx=>invoiceService(tx).voidDraftInvoice(actor,invoiceId,expectedVersion,key)); }
export async function invoiceWorkspace(actor: WorkContext) { return purchasedFinanceRead(actor,db=>financeReadService(db).invoiceWorkspace(actor)); }
export async function postInvoice(actor: WorkContext, invoiceId: string, input: z.input<typeof invoicePostingSchema>, id: string, ownedTransaction?: SqlDatabase) { return ownedTransaction ? invoiceService(ownedTransaction).postInvoice(actor,invoiceId,input,id) : withFinanceDocumentPost(actor,"invoice",invoiceId,{key:id,operation:"finance.invoice.post"},tx=>invoiceService(tx).postInvoice(actor,invoiceId,input,id)); }
export async function aging(actor: WorkContext, kind: "payable" | "receivable", asOf: string, chartId?: string) { return purchasedFinanceRead(actor,db=>financeReadService(db).aging(actor,kind,asOf,chartId)); }
export async function createPayment(actor: WorkContext, input: {
    partyId?: string;
    kind: "payment" | "receipt" | "refund";
    paymentNumber: string;
    paymentDate: string;
    currency: string;
    amount: string;
    bankAccount?: string;
    settlementInvoiceId?: string;
    correctionPaymentId?: string;
}, id: string) { if(input.correctionPaymentId){if(!input.settlementInvoiceId)throw new ApiError(422,"SUPPLIER_CORRECTION_SOURCE_REQUIRED","Choose the original purchasing invoice for this correction.");return withSupplierPaymentCorrection(actor,{kind:"create",invoiceId:input.settlementInvoiceId,correctionPaymentId:input.correctionPaymentId},{key:id,operation:"finance.payment.create"},tx=>paymentService(tx).createPayment(actor,input,id),()=>withFinancePurchasedCommand(actor,{key:id,operation:"finance.payment.create",purpose:"settle-existing",capability:"finance.banking"},tx=>paymentService(tx).createPayment(actor,input,id)));}return withLegacyPaymentCommand(actor,input.settlementInvoiceId?{kind:"invoice",id:input.settlementInvoiceId}:undefined,{key:id,operation:"finance.payment.create",purpose:input.settlementInvoiceId?"settle-existing":"new-work"},tx=>paymentService(tx).createPayment(actor,input,id)); }
export async function approvePayment(actor: WorkContext, paymentId: string, input: {
    expectedVersion: number;
    proof: string;
}, id: string) { return withSupplierPaymentCorrection(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.approve"},tx=>paymentService(tx).approvePayment(actor,paymentId,input,id),()=>withLegacyPaymentCommand(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.approve",purpose:"settle-existing"},tx=>paymentService(tx).approvePayment(actor,paymentId,input,id))); }
export async function releasePayment(actor: WorkContext, paymentId: string, input: {
    expectedVersion: number;
    proof: string;
}, id: string) { return withSupplierPaymentCorrection(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.release"},tx=>paymentService(tx).releasePayment(actor,paymentId,input,id),()=>withLegacyPaymentCommand(actor,{kind:"payment",id:paymentId},{key:id,operation:"finance.payment.release",purpose:"settle-existing"},tx=>paymentService(tx).releasePayment(actor,paymentId,input,id))); }
export async function confirmPayment(actor: WorkContext, paymentId: string, input: z.input<typeof confirmPaymentSchema>, key: string) {
 const run=async(owned?:SqlDatabase)=>{const confirm=async(tx:SqlDatabase)=>{const result=await paymentService(tx).confirmPayment(actor,paymentId,input,key);await ensureCustomerReceipt(tx,actor,paymentId);return result;};if(owned)return confirm(owned);return financeTransaction((await resources(actor)).write,confirm);};
 return withSupplierPaymentCorrection(actor,{kind:"payment",id:paymentId},{key,operation:"finance.payment.confirm",bankTransactionId:input.bankTransactionId},run,()=>withLegacyPaymentCommand(actor,{kind:"payment",id:paymentId},{key,operation:"finance.payment.confirm",purpose:"settle-existing"},run));
}
export async function allocatePayment(actor: WorkContext, paymentId: string, input: {
    invoiceId: string;
    amount: string;
    expectedVersion: number;
}, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.payment.allocate",purpose:"settle-existing",capability:"finance.banking"},tx=>paymentService(tx).allocatePayment(actor,paymentId,input,key)); }
export async function exportPaymentFile(actor: WorkContext, paymentIds: string[], id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.payment.export",purpose:"history",capability:"finance.banking"},tx=>paymentService(tx).exportPaymentFile(actor,paymentIds,id)); }
export async function bankWorkspace(actor: WorkContext, query?: {
    print?: string;
    transactionCursor?: string;
    statementCursor?: string;
    match?: string;
    new?: string;
    chart?: string;
    view?: string;
    q?: string;
}) { return purchasedFinanceRead(actor,db=>financeReadService(db).bankWorkspace(actor,query),"finance.banking"); }
export async function importBankStatement(actor: WorkContext, input: {
    settlementPaymentId?: string;
    bankAccount: string;
    statementNumber: string;
    statementDate: string;
    opening: string;
    closing: string;
    closingFxRate?: string;
    sourceHash: string;
    rows: Array<{
        externalId: string;
        transactionDate: string;
        description?: string;
        amount: string;
        currency: string;
    }>;
}, key: string, ownedTransaction?: SqlDatabase) {
 if(input.settlementPaymentId){
  if(ownedTransaction)throw new ApiError(503,"TRANSACTION_OWNERSHIP_REQUIRED","Source-scoped bank evidence uses the normal controlled settlement owner.");
  // Non-Field source-scoped imports never satisfied this Service-only route.
  // Native Field imports have already left this implementation entirely.
  return withLegacyPaymentCommand(actor,{kind:"payment",id:input.settlementPaymentId},{key,operation:"finance.bank.import",purpose:"settle-existing"},async()=>{
   throw new ApiError(422,"SERVICE_PAYMENT_BANK_SOURCE_INVALID","Import one exact bank receipt for the released Service payment's account, currency, date and amount.");
  });
 }
 return ownedTransaction ? bankService(ownedTransaction).importBankStatement(actor,input,key) : withFinancePurchasedCommand(actor,{key,operation:"finance.bank.import",purpose:"settle-existing",capability:"finance.banking"},tx=>bankService(tx).importBankStatement(actor,input,key));
}
/** Exact instruction-scoped entry; transport cannot supply a trusted marker. */
export async function importRefundBankEvidence(actor:WorkContext,instructionId:string,raw:unknown,key:string){
 const input=refundBankEvidenceSchema.parse(raw);
 return withRefundBankEvidenceImport(actor,instructionId,input,key,(database,witness,bankInput)=>bankService(database,witness).importBankStatement(actor,bankInput,key));
}
/** Closed Payroll owner composition; validates the actual private unit before any import. */
export function importPayrollOtherBankEvidenceInOwnedUnit(database:SqlDatabase,actor:WorkContext,runId:string,input:PayrollOtherBankEvidenceInput,key:string,contextKey:string){return withPayrollOtherBankEvidence(database,actor,runId,input,key,contextKey,(write,witness,bankInput)=>bankService(write,undefined,witness).importBankStatement(actor,bankInput,key));}
export async function reconcileBankTransaction(actor: WorkContext, transactionId: string, input: {
    expectedVersion: number;
    matchedType: string;
    matchedId: string;
    proof: string;
    attachmentSetIds: string[];
}, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.bank.reconcile",purpose:"settle-existing",capability:"finance.banking"},tx=>bankService(tx).reconcileBankTransaction(actor,transactionId,input,key)); }
export async function createTaxCode(actor: WorkContext, input: z.infer<typeof taxCodeSchema>, id: string) { return withFinanceConfigurationCommand(actor,{key:id,operation:"finance.tax-code.create",purpose:"new-work"},tx=>configurationService(tx).createTaxCode(actor,input,id)); }
export { assetSchema, createAsset, depreciateAsset } from "@erpx/finance-server/public/finance-assets";
export async function createBudget(actor: WorkContext, input: z.infer<typeof budgetSchema>, id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.budget.create",purpose:"new-work"},tx=>configurationService(tx).createBudget(actor,input,id)); }
export async function createLease(actor: WorkContext, input: z.infer<typeof leaseSchema>, id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.lease.create",purpose:"new-work",capability:"finance.advanced"},tx=>configurationService(tx).createLease(actor,input,id)); }
export async function createLoan(actor: WorkContext, input: z.infer<typeof loanSchema>, id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.loan.create",purpose:"new-work",capability:"finance.advanced"},tx=>configurationService(tx).createLoan(actor,input,id)); }
export async function createRevenueContract(actor: WorkContext, input: z.infer<typeof revenueContractSchema>, id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.revenue-contract.create",purpose:"new-work"},tx=>configurationService(tx).createRevenueContract(actor,input,id)); }
export async function createRevenueObligation(actor: WorkContext, input: z.infer<typeof revenueObligationSchema>, id: string) { return withFinancePurchasedCommand(actor,{key:id,operation:"finance.revenue-obligation.create",purpose:"new-work"},tx=>configurationService(tx).createRevenueObligation(actor,input,id)); }
export async function financeOverviewCounts(actor: WorkContext) { return purchasedFinanceRead(actor,db=>financeReadService(db).financeOverviewCounts(actor)); }
export async function invoicesPage(actor: WorkContext, query: {
    q?: string;
    kind?: string;
    status?: string;
    queue?: string;
    cursor?: string;
    chartId?: string;
}) { return purchasedFinanceRead(actor,db=>financeReadService(db).invoicesPage(actor,query)); }
/** Read a statement by ID without depending on the current register cursor. */
export async function bankStatementDetail(actor: WorkContext, id: string, page = 1) { return purchasedFinanceRead(actor,db=>financeReadService(db).bankStatementDetail(actor,id,page),"finance.banking"); }

function configurationService(provided?: SqlDatabase,boundRequest?:unknown) {
    let pending: Promise<SqlDatabase> | undefined;
    const requestIdentity=(input:unknown)=>boundRequest??input;
    const db = (actor: WorkContext) => pending ??= financeOwnedDatabase(actor, provided);
    return createFinanceConfiguration({ error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, id: () => crypto.randomUUID(), ready: async (actor) => { await db(actor); }, prior: async <Result>(actor:WorkContext,id:string,operation:string,input:unknown) => priorCommand<Result>(await db(actor), actor, id, operation, requestIdentity(input)), moneyScale: async (companyId, currency) => requireFinanceMoneyScale(await pending!, companyId, currency), commitCreateChart: async (facts) => {
            const { chartId, actor, input, now, id, result } = facts;
            const write = await db(actor);
            const pendingStatements: SqlStatement[] = [];
            pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_1', [chartId, actor.companyId, input.name, input.baseCurrency, input.accountingBasis, actor.userId, now, now]));
            return saveCommand(write, actor, id, "finance.chart.create", requestIdentity(input), result, pendingStatements);
        },
        accountChart: async (facts) => {
            const { input, actor } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{
                id: string;
                base_currency: string;
            }>('finance_rd_fin_chart_row', [input.chartId, actor.companyId], await db(actor));
        },
        commitCreateAccount: async (facts) => {
            const { accountId, input, actor, chart, now, id, result } = facts;
            const write = await db(actor);
            const pendingStatements: SqlStatement[] = [];
            pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_2', [accountId, input.chartId, actor.companyId, input.code, input.name, input.category, input.parentId ?? null, input.currency ?? chart.base_currency, input.isControl || input.controlKind !== "none" ? 1 : 0, input.controlKind, now, now]));
            return saveCommand(write, actor, id, "finance.account.create", requestIdentity(input), result, pendingStatements);
        },
        commitCreatePeriod: async (facts) => { const { periodId, actor, input, now, id, result } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_4', [periodId, actor.companyId, input.name, input.startDate, input.endDate, now])); return saveCommand(write, actor, id, "finance.period.create", requestIdentity(input), result, pendingStatements); },
        commitCreateParty: async (facts) => { const { partyId, actor, input, now, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_5', [partyId, actor.companyId, input.kind, input.code, input.name, input.currency, input.taxRegistration ?? null, input.paymentTermsDays, decimalToMinor(input.creditLimit), now, now])); return saveCommand(write, actor, id, "finance.party.create", requestIdentity(input), output, pendingStatements); },
        commitCreateTaxCode: async (facts) => { const { taxId, actor, input, rate, recoverable, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_6', [taxId, actor.companyId, input.code, input.name, rate, recoverable, input.effectiveFrom, input.effectiveTo ?? null, "active"])); return saveCommand(write, actor, id, "finance.tax-code.create", input, output, pendingStatements); },
        commitCreateBudget: async (facts) => { const { budgetId, actor, input, now, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_7', [budgetId, actor.companyId, input.name, input.fiscalYear, input.currency, actor.userId, now, now])); return saveCommand(write, actor, id, "finance.budget.create", input, output, pendingStatements); },
        commitCreateLease: async (facts) => { const { leaseId, actor, input, payment, rate, now, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_8', [leaseId, actor.companyId, input.leaseNumber, input.counterparty, input.currency, input.commencementDate, input.endDate, input.paymentFrequency, payment, rate, actor.userId, now, now])); return saveCommand(write, actor, id, "finance.lease.create", input, output, pendingStatements); },
        commitCreateLoan: async (facts) => { const { loanId, actor, input, principal, now, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_9', [loanId, actor.companyId, input.loanNumber, input.lender, input.currency, principal, decimalToMinor(input.annualRate, 6), input.commencementDate, input.maturityDate, principal, actor.userId, now, now])); return saveCommand(write, actor, id, "finance.loan.create", input, output, pendingStatements); },
        revenueCustomer: async (facts) => { const { input, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_fin4_customer_party', [input.customerId, actor.companyId], write); },
        commitCreateRevenueContract: async (facts) => { const { contractId, actor, input, now, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_10', [contractId, actor.companyId, input.customerId, input.contractNumber, input.currency, decimalToMinor(input.transactionPrice), actor.userId, now, now])); return saveCommand(write, actor, id, "finance.revenue-contract.create", input, output, pendingStatements); },
        revenueContract: async (facts) => { const { input, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_fin4_revenue_contract_row', [input.contractId, actor.companyId], write); },
        commitCreateRevenueObligation: async (facts) => { const { obligationId, input, actor, id, output } = facts; const write = await db(actor); const pendingStatements: SqlStatement[] = []; pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_11', [obligationId, input.contractId, input.description, decimalToMinor(input.allocated), input.recognitionMethod, input.startDate, input.endDate ?? null, input.revenueAccountId, input.deferredAccountId])); return saveCommand(write, actor, id, "finance.revenue-obligation.create", input, output, pendingStatements); } });
}

function invoiceService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined;
    const db = (actor: WorkContext) => pending ??= resources(actor).then(runtime => {
        if (provided) {
            const owner = runtime.write as SqlDatabase & {
                assertActiveTransaction?: (db: SqlDatabase) => void;
            };
            if (!owner.assertActiveTransaction)
                throw new ApiError(503, 'TRANSACTION_OWNERSHIP_REQUIRED', ownershipMessage);
            owner.assertActiveTransaction(provided);
        }
        return provided ?? runtime.write;
    });
    let ownershipMessage = 'Billing requires an owned PostgreSQL transaction.';
    let aiSteps: SqlStatement[] = [], lineRevision: Awaited<ReturnType<typeof prepareInvoiceLineRevision>> | undefined, attachmentBinding: Awaited<ReturnType<typeof prepareAttachmentBinding>> | null = null, native: Awaited<ReturnType<typeof nativeInvoicePosting>> | null = null, matched: Awaited<ReturnType<typeof import("@erpx/procurement-server/public/supplier-bill-matching").matchedInvoicePosting>> | null = null, journalNative: Awaited<ReturnType<typeof journalStatements>> | undefined, goods: Awaited<ReturnType<typeof import("@erpx/commerce-server/public/commerce-goods-accounting").prepareCommerceInvoiceGoods>> | null = null, snapshot: SqlStatement | undefined;
    return createInvoiceService({ error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, ready: async (actor, action) => { ownershipMessage = action === 'post' ? 'Invoice posting requires an owned PostgreSQL transaction.' : 'Billing requires an owned PostgreSQL transaction.'; await db(actor); }, moneyScale: async (companyId, currency) => requireFinanceMoneyScale(await pending!, companyId, currency), replay: async <Result>(actor:WorkContext,key:string,operation:string,id:string,input:unknown) => replayCommand<Result>(await db(actor), actor, key, operation, id, input), invoiceAccounts: async (actor, currency, ids) => (await nativeFinanceReadAll<{id:string;chart_id:string}>('finance_rd_invoice_accounts_ids',[actor.companyId,currency,ids.join(',')],await db(actor))).results, prepareAiDraft: async (actor, proposalId, invoiceId, input, key) => { aiSteps = await (await import('@erpx/finance-server/public/finance-ai')).financeAiDraftApplication(await db(actor), actor, await (await import('../../../../../platform/runtime/server/src/public/runtime')).runtimeEnv(), proposalId, invoiceId, input, key); }, businessBilled: async (actor, id) => !!await nativeFinanceReadFirst('finance_rd_fin2_business_billed', [id, actor.companyId], await db(actor)), editableInvoice: async (actor, id, version) => nativeFinanceReadFirst<{ line_mode: string }>('finance_rd_fin2_editable_invoice', [id, actor.companyId, version], await db(actor)), prepareLines: async (actor, input, id, revision, amounts, key) => { lineRevision = await prepareInvoiceLineRevision(await db(actor), actor, input, id, revision, amounts, key); return { mode: lineRevision.mode, revision: lineRevision.revision, count: lineRevision.count }; }, postableInvoice: async (actor, id) => nativeFinanceReadFirst<FinanceRow>('finance_rd_fin2_postable_invoice', [id, actor.companyId], await db(actor)), invoiceChart: async (actor, accountId) => nativeFinanceReadFirst<{ chart_id: string; base_currency: string }>('finance_rd_fin2_invoice_chart', [accountId, actor.companyId], await db(actor)), prepareReviewAttachments: async (actor, invoiceId, version, attachmentSetIds, id) => { attachmentBinding = await prepareAttachmentBinding(await db(actor), actor, { attachmentSetIds, bindingContract: { targetType: 'supplier_bill', bindingType: 'supplier_bill_posting', contexts: [{ purposeKey: 'bill_match_support', componentKind: 'action', componentRef: 'invoice-review' }] }, targetId: invoiceId, expectedTargetVersion: version, commandId: id, bindingId: `${invoiceId}:${version + 1}` }); }, nativeLines: async (actor, invoice, id) => { native = await nativeInvoicePosting(await db(actor), actor, invoice, id); return native ? { lines: native.lines } : null; }, matchedLines: async (actor, invoice, id) => { matched = await (await import('@erpx/procurement-server/public/supplier-bill-matching')).matchedInvoicePosting(await db(actor), actor, invoice, id); return matched ? { lines: matched.lines } : null; }, prepareJournal: async (actor, input, key, status) => { const write = await db(actor), plan = await journalPreparation(write)(actor, input, key, status); journalNative = await journalStatements(write, actor, input, key, status, plan); return plan; }, prepareGoods: async (actor, { invoice, key, periodId, entryDate, gainAccountId, lossAccountId }) => { goods = await (await import('@erpx/commerce-server/public/commerce-goods-accounting')).prepareCommerceInvoiceGoods(await db(actor), actor, { invoice, journal: journalNative!, key, periodId, entryDate, gainAccountId, lossAccountId }); }, preparePostedMoney: async (actor, invoiceId, invoice, total) => {
            const write = await db(actor);
            const draftSnapshot = await nativeFinanceReadFirst('finance_rd_money_invoice_snapshot_exists',[actor.companyId, invoiceId, `draft:v${invoice.line_revision}`],write);
            const original=draftSnapshot?{sourceType:"finance_invoice",sourceId:invoiceId,amountKind:`draft:v${invoice.line_revision}`} : null;
            snapshot = original ? (await snapshotMoneyCarry(write, actor, { sourceType: "finance_invoice", sourceId: invoiceId, amountKind: "total", transactionDate: String(invoice.invoice_date), amountUnits: String(total), original })).statement : await legacyMoneySnapshot(write, actor, { sourceType: "finance_invoice", sourceId: invoiceId, amountKind: "total", transactionDate: String(invoice.invoice_date), currency: String(invoice.currency), amountUnits: total });
        }, commitDraft: async ({ actor, input, id, existingId, invoiceId, operation, subtotal, tax, total, revision, now }) => {
            const write = await db(actor);
            const revisionNative = lineRevision!;
            return nativeFinanceCommandCommit(write, actor, id, operation, input, invoiceId, existingId ? (input.expectedVersion ?? 0) + 1 : 1, { id: invoiceId, total: minorToDecimal(total), outstanding: minorToDecimal(total), status: "draft", version: existingId ? (input.expectedVersion ?? 0) + 1 : 1 }, [
                ...aiSteps,
                ...revisionNative.guards,
                ...(existingId ? [nativeFinanceGuard('finance_guard_invoice_draft_standalone', id, 'invoice-version', [existingId, actor.companyId, input.expectedVersion ?? 0])] : []),
                nativeFinanceGuard('finance_guard_party_active', id, "party", [input.partyId!, actor.companyId, input.kind === "payable" ? "supplier" : "customer", input.currency]),
                existingId ? await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_16', [input.partyId, input.kind, input.invoiceNumber, input.invoiceDate, input.dueDate, input.currency, subtotal, tax, total, total, input.taxCode ?? null, input.debitAccountId, input.creditAccountId, input.taxAccountId ?? null, actor.userId, now, existingId]): await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_17', [invoiceId, actor.companyId, input.partyId, input.kind, input.invoiceNumber, input.invoiceDate, input.dueDate, input.currency, subtotal, tax, total, total, input.taxCode ?? null, input.debitAccountId, input.creditAccountId, input.taxAccountId ?? null, "standalone", null, actor.userId, now, now]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_18', [revisionNative.mode, revision, invoiceId, actor.companyId]),
                ...revisionNative.steps,
            ]);
        }, commitPost: async ({ actor, invoiceId, input, id, invoice, baseTotal, now }) => {
            const write = await db(actor), journal = journalNative!;
            return nativeFinanceCommandCommit(write, actor, id, "finance.invoice.post", input, invoiceId, Number(invoice.version) + 1, { id: invoiceId, status: "posted", journalId: journal.result.id }, [
                nativeFinanceGuard('finance_guard_invoice_draft_status', id, 'invoice', [invoiceId, actor.companyId, invoice.version]), ...(attachmentBinding?.guards ?? []), ...(native?.guards ?? []), ...journal.steps,
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_19', [journal.result.id, journal.result.fxRateMicros, baseTotal, baseTotal, actor.userId, now, now, invoiceId]),
                ...(snapshot ? [snapshot] : []),
                ...(goods?.steps ?? []), ...(matched?.steps ?? []),
                ...(attachmentBinding?.steps ?? []),
            ]);
        }, commitVoid: async ({ actor, invoiceId, expectedVersion, key, now }) => {
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.invoice.void", { expectedVersion }, invoiceId, expectedVersion + 1, { id: invoiceId, status: "voided", version: expectedVersion + 1 }, 'finance_stmt_20', [now, invoiceId], [
                nativeFinanceGuard('finance_guard_invoice_draft_standalone', key, 'draft', [invoiceId, actor.companyId, expectedVersion]),
            ]);
        } });
}
function paymentService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined;
    const db = (actor: WorkContext) => pending ??= resources(actor).then(r => provided ?? r.write);
    let requestedSnapshot: SqlStatement | undefined, withholding: Awaited<ReturnType<typeof readyPaymentWithholding>> | null = null, attachmentBinding: Awaited<ReturnType<typeof prepareAttachmentBinding>> | null = null, snapshot: SqlStatement | undefined, bankSnapshot: SqlStatement | undefined, withheldSnapshot: SqlStatement | null = null, taxConsumption: Awaited<ReturnType<typeof prepareWithholdingConsumption>> | null = null;
    const journals = new Map<string, Awaited<ReturnType<typeof journalStatements>>>();
    return createFinancePayments({ settlementInvoice: async (actor,id) => nativeFinanceReadFirst<FinanceRow>('finance_rd_settlement_invoice_share',[id,actor.companyId],await db(actor)), error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, id: () => crypto.randomUUID(), digest: hash, ready: async (actor) => { await db(actor); }, prior: async <Result>(actor:WorkContext,key:string,operation:string,input:unknown) => priorCommand<Result>(await db(actor), actor, key, operation, input), replay: async <Result>(actor:WorkContext,key:string,operation:string,id:string,input:unknown) => replayCommand<Result>(await db(actor), actor, key, operation, id, input), moneyScale: async (companyId, currency) => requireFinanceMoneyScale(await pending!, companyId, currency), prepareRequestedMoney: async (actor, paymentId, input, currency, amount) => { requestedSnapshot = await legacyMoneySnapshot(await db(actor), actor, { sourceType: 'finance_payment', sourceId: paymentId, amountKind: 'requested', transactionDate: input.paymentDate, currency, amountUnits: amount }); }, withholding: async (actor, payment, key, date, allocations) => { withholding = await readyPaymentWithholding(await db(actor), actor, payment, key, date, allocations); return withholding ? { source: { liabilityAccountId: withholding.source.liabilityAccountId } } : null; }, prepareAttachments: async (actor, paymentId, input, key) => { attachmentBinding = await prepareAttachmentBinding(await db(actor), actor, { attachmentSetIds: input.attachmentSetIds, bindingContract: { targetType: 'finance_payment', bindingType: 'finance_payment_confirmation', contexts: [{ purposeKey: 'payment_proof', componentKind: 'action', componentRef: 'bank-confirmation' }] }, targetId: paymentId, expectedTargetVersion: input.expectedVersion, commandId: key, bindingId: `${paymentId}:${input.expectedVersion + 1}` }); }, functionalFx: async (actor, currency, baseCurrency, date) => confirmedFunctionalFxMicros(await db(actor), actor, currency, baseCurrency, date), prepareJournal: async (actor, input, key, status) => { const write = await db(actor), plan = await journalPreparation(write)(actor, input, key, status); journals.set(plan.result.id, await journalStatements(write, actor, input, key, status, plan)); return plan; }, prepareSettlementEvidence: async (actor, paymentId, payment, bank, journal, key, netBankMinor) => {
            const write = await db(actor);
            snapshot = await legacyMoneySnapshot(write, actor, { sourceType: "finance_payment", sourceId: paymentId, amountKind: "settled", transactionDate: String(bank.transaction_date), currency: String(payment.currency), amountUnits: Number(payment.amount_minor) });
            bankSnapshot = await legacyMoneySnapshot(write, actor, { sourceType: "finance_payment", sourceId: paymentId, amountKind: "bank_settled", transactionDate: String(bank.transaction_date), currency: String(payment.currency), amountUnits: netBankMinor });
            withheldSnapshot = withholding && Number(payment.withheld_minor) > 0 ? await legacyMoneySnapshot(write, actor, { sourceType: "finance_payment", sourceId: paymentId, amountKind: "withheld", transactionDate: String(bank.transaction_date), currency: "THB", amountUnits: Number(payment.withheld_minor) }) : null;
            taxConsumption = withholding ? await prepareWithholdingConsumption(write, actor, withholding, { commandId: key, paymentId, bankTransactionId: String(bank.id), bankDate: String(bank.transaction_date), journalId: journal.result.id }) : null;
        }, commitCreate: async ({ actor, input, id, paymentId, amount, currency, now, output }) => {
            const write = await db(actor), pendingStatements: SqlStatement[] = [];
            pendingStatements.push(...(input.settlementInvoiceId ? [nativeFinanceGuard('finance_guard_invoice_settlement_source', id, "settlement-source", [input.settlementInvoiceId, actor.companyId, input.partyId!, currency, input.kind==="receipt"?"receivable":"payable", amount])] : []), requestedSnapshot!, nativeFinanceGuard('finance_guard_party_active', id, "party", [input.partyId!, actor.companyId, input.kind === "payment" ? "supplier" : "customer", currency]), nativeFinanceGuard('finance_guard_bank_account_currency', id, "bank-account", [input.bankAccount!, actor.companyId, currency]), await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_21', [paymentId, actor.companyId, input.partyId, input.kind, input.paymentNumber, input.paymentDate, currency, amount, amount, input.bankAccount, actor.userId, now, now]));
            return saveCommand(write, actor, id, "finance.payment.create", input, output, pendingStatements);
        }, commitApprove: async ({ actor, paymentId, input, id, now, output }) => { const write = await db(actor), pendingStatements: SqlStatement[] = []; pendingStatements.push(...(withholding?.guards ?? [])); pendingStatements.push(nativeFinanceGuard('finance_guard_payment_draft_version', id, "payment-version", [paymentId, actor.companyId, input.expectedVersion, actor.userId])); pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_22', [actor.userId, now, paymentId, input.expectedVersion, actor.companyId]), financeOwnerDecisionEffects(write).appendReviewedDecision({id:crypto.randomUUID(),commandId:id,recordId:paymentId,action:"finance.payment.approve",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:input.expectedVersion,inputDigest:await hash(input),createdAt:now})); return saveCommand(write, actor, id, "finance.payment.approve", input, output, pendingStatements); }, commitRelease: async ({ actor, paymentId, input, id, now, output }) => { const write = await db(actor), pendingStatements: SqlStatement[] = []; pendingStatements.push(...(withholding?.guards ?? [])); pendingStatements.push(nativeFinanceGuard('finance_guard_payment_approved_version', id, "payment-version", [paymentId, actor.companyId, input.expectedVersion, actor.userId, actor.userId])); pendingStatements.push(await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_23', [actor.userId, now, paymentId, input.expectedVersion, actor.companyId]), financeOwnerDecisionEffects(write).appendReviewedDecision({id:crypto.randomUUID(),commandId:id,recordId:paymentId,action:"finance.payment.release",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:input.expectedVersion,inputDigest:await hash(input),createdAt:now})); return saveCommand(write, actor, id, "finance.payment.release", input, output, pendingStatements); }, commitConfirm: async ({ actor, paymentId, input, key, payment, bank, signed, byId, amounts, baseAllocations, settlementRate, basePayment, journal: plan, fxJournal: fxPlan, gain, loss, netBankMinor, now }) => {
            const write = await db(actor), journal = journals.get(plan.result.id)!, fxJournal = fxPlan ? journals.get(fxPlan.result.id)! : null;
            return nativeFinanceCommandCommit(write, actor, key, "finance.payment.confirm", input, paymentId, input.expectedVersion + 1, { id: paymentId, status: "settled", version: input.expectedVersion + 1, journalId: journal.result.id, fxJournalId: fxJournal?.result.id ?? null, realizedFx: minorToDecimal(gain - loss), bankTransactionId: bank.id, withheldMinor: Number(payment.withheld_minor ?? 0), netBankMinor, withholdingDocumentId: taxConsumption?.documentId ?? null }, [
                ...(attachmentBinding?.guards ?? []), ...(withholding?.guards ?? []),
                nativeFinanceGuard('finance_guard_payment_released_version', key, 'payment', [paymentId, actor.companyId, input.expectedVersion, actor.userId, actor.userId, actor.userId]),
                nativeFinanceGuard('finance_guard_bank_transaction_match', key, "bank", [bank.id, actor.companyId, input.bankVersion, payment.bank_account, payment.currency, signed, payment.payment_date]),
                ...input.allocations.map((item, index) => nativeFinanceGuard('finance_guard_invoice_allocatable', key, `invoice-${index}`, [item.invoiceId, actor.companyId, byId.get(item.invoiceId)!.version, amounts[index]])),
                ...journal.steps,
                ...(fxJournal?.steps ?? []),
                ...await Promise.all(baseAllocations.map(async (item, index) => nativeFinanceOwnerWrite(write, actor, 'finance_stmt_24', [`allocation-${key}-${index}`, actor.companyId, paymentId, item.invoiceId, item.amount, item.baseInvoice, item.baseSettlement, item.difference, actor.userId, now]))),
                ...await Promise.all(baseAllocations.map(async item => nativeFinanceOwnerWrite(write, actor, 'finance_stmt_25', [item.amount, item.baseInvoice, item.amount, now, item.invoiceId]))),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_26', [journal.result.id, settlementRate, basePayment, fxJournal?.result.id ?? null, now, paymentId]),
                snapshot!, bankSnapshot!, ...(withheldSnapshot ? [withheldSnapshot] : []), ...(taxConsumption?.steps ?? []),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_27', [paymentId, bank.id]),
                ...(attachmentBinding?.steps ?? []),
                financeOwnerDecisionEffects(write).appendReviewedDecision({id:crypto.randomUUID(),commandId:key,recordId:paymentId,action:"finance.payment.confirm",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:input.expectedVersion,inputDigest:await hash(input),createdAt:now}),
            ]);
        }, commitReverse: async ({ actor, paymentId, input, id, payment, allocations, now, reversal, fxReversal }) => {
            const write = await db(actor);
            const steps: SqlStatement[] = [
                nativeFinanceGuard('finance_guard_payment_settled', id, 'payment', [paymentId, actor.companyId, input.expectedVersion]),
                nativeFinanceGuard('finance_guard_payment_bank_match', id, 'bank-match', [actor.companyId, paymentId]),
                nativeFinanceGuard('finance_guard_period_open_dates', id, "period", [input.periodId, actor.companyId, input.entryDate, input.entryDate]),
                nativeFinanceGuard('finance_guard_payment_not_reversed', id, 'not-reversed', [paymentId]),
                nativeFinanceGuard('finance_guard_payment_credited_source', id, 'credited-payment-source', [paymentId, actor.companyId]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_28', [reversal, input.periodId, `PAY-REV-${id}`, input.entryDate, paymentId, input.reason, actor.userId, actor.userId, now, now, now, payment.journal_id]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_29', [reversal, reversal, payment.journal_id]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_30', [actor.userId, now, now, payment.journal_id]),
                ...(fxReversal ? [
                    nativeFinanceGuard('finance_guard_fx_journal_posted', id, 'fx-journal', [payment.fx_journal_id, actor.companyId]),
                    await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_31', [fxReversal, input.periodId, `PAY-FX-REV-${id}`, input.entryDate, paymentId, input.reason, actor.userId, actor.userId, now, now, now, payment.fx_journal_id]),
                    await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_32', [fxReversal, fxReversal, payment.fx_journal_id]),
                    await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_33', [actor.userId, now, now, payment.fx_journal_id]),
                ] : []),
            ];
            for (const allocation of allocations) {
                steps.push(financeCloseCommerceSource(write).reversalGuard(id,`return-${allocation.id}`,allocation.invoice_id), nativeFinanceGuard('finance_guard_invoice_outstanding_floor', id, `invoice-${allocation.id}`, [allocation.invoice_id, allocation.outstanding_minor, allocation.amount_minor]), await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_34', [allocation.amount_minor, allocation.base_invoice_minor, allocation.amount_minor, now, allocation.invoice_id]));
            }
            const taxReversal = await prepareWithholdingReversal(write, actor, payment, id, reversal, input.reason);
            const originalMoney = await nativeFinanceReadFirst<{
                present: number;
            }>('finance_rd_fin2_settled_money', [actor.companyId, paymentId], write);
            const supplierMoney=await prepareSupplierReversalMoney(write,actor,{key:id,paymentId,journalId:reversal,amount:Number(payment.amount_minor),currency:String(payment.currency),entryDate:input.entryDate,at:now});
            const moneyReversal = supplierMoney ? {statement:supplierMoney} : originalMoney ? await snapshotMoneyReversal(write, actor, { sourceType: "finance_payment_reversal", sourceId: reversal, amountKind: "gross", transactionDate: input.entryDate, original: { sourceType: "finance_payment", sourceId: paymentId, amountKind: "settled" }, amountUnits: String(payment.amount_minor) }) : null;
            const taxMoneyReversals: SqlStatement[] = [];
            if (payment.withholding_assessment_id) {
                for (const [amountKind, amount] of [["bank_settled", Number(payment.amount_minor) - Number(payment.withheld_minor)], ["withheld", Number(payment.withheld_minor)]] as const) {
                    const source = await nativeFinanceReadFirst('finance_rd_money_payment_snapshot_exists',[actor.companyId, paymentId, amountKind],write);
                    if (source && amount > 0)
                        taxMoneyReversals.push((await snapshotMoneyReversal(write, actor, { sourceType: "finance_payment_reversal", sourceId: reversal, amountKind, transactionDate: input.entryDate, original: { sourceType: "finance_payment", sourceId: paymentId, amountKind }, amountUnits: String(amount) })).statement);
                }
            }
            steps.push(...taxReversal, ...(moneyReversal ? [moneyReversal.statement] : []), ...taxMoneyReversals, await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_35', [actor.companyId, paymentId]), await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_36', [now, paymentId]), await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_37', [`payment-correction-${id}`, paymentId, reversal, fxReversal, input.reason, actor.userId, now]));
            return nativeFinanceCommandCommit(write, actor, id, "finance.payment.reverse", input, paymentId, input.expectedVersion + 1, { id: paymentId, status: "voided", version: input.expectedVersion + 1, reversalJournalId: reversal }, steps);
        }, commitAllocation: async ({ actor, paymentId, input, key, amount, now }) => {
            const write = await db(actor);
            return nativeFinanceCommit(write, actor, key, "finance.payment.allocate", input, paymentId, input.expectedVersion + 1, { paymentId, invoiceId: input.invoiceId, allocated: minorToDecimal(amount) }, 'collab_payment_allocate', [`allocation-${key}`, actor.companyId, paymentId, input.invoiceId, amount, amount, amount, actor.userId, now, amount, amount, now, paymentId, amount, amount, amount, now, input.invoiceId], [
                nativeFinanceGuard('finance_guard_supplier_reservation', key, "supplier-reservation", [input.invoiceId]),
                nativeFinanceGuard('finance_guard_payment_allocation_targets', key, "targets", [input.invoiceId, paymentId, actor.companyId, input.expectedVersion, amount, amount]),
                nativeFinanceGuard('finance_guard_payment_allocation_history', key, "allocation-history", [input.invoiceId, paymentId, actor.companyId]),
            ]);
        }, commitExport: async ({ actor, id, input, output }) => saveCommand(await db(actor), actor, id, 'finance.payment.export', input, output, []), reviewPayment: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin4_payment_row', [paymentId, actor.companyId], write); },
        releasedApprovedPayment: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin2_approved_payment', [paymentId, actor.companyId], await db(actor)); },
        confirmationPayment: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin5_confirmation_payment', [paymentId, actor.companyId], write); },
        allocationInvoices: async (facts) => { const { ids, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_invoices_ids',[actor.companyId,ids.join(',')],write)).results; },
        confirmationBank: async (facts) => { const { input, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin4_bank_txn_row', [input.bankTransactionId, actor.companyId], write); },
        confirmationBankAccount: async (facts) => { const { payment, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin3_bank_account', [payment.bank_account, actor.companyId], write); },
        confirmationAccounts: async (facts) => { const { accountIds, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_confirmation_accounts_ids',[actor.companyId,[...new Set(accountIds)].join(',')],write)).results; },
        realizedFxAccounts: async (facts) => { const { actor, bankAccount, gain, input, loss } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin5_realized_fx_accounts', [actor.companyId, bankAccount.chart_id, bankAccount.base_currency, gain ? input.fxGainAccountId! : "", loss ? input.fxLossAccountId! : ""], write)).results; },
        reversedPayment: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin3_paid_payment', [paymentId, actor.companyId], write); },
        reversalAllocations: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin3_payment_allocations', [paymentId, actor.companyId], write)).results; },
        creditedSource: async (facts) => { const { paymentId, actor } = facts; const write = await db(actor); return !!await nativeFinanceReadFirst('finance_rd_fin3_correction_exists', [paymentId, actor.companyId], write); },
        exportedPayments: async (facts) => { const { paymentIds, actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_exported_payments_ids',[actor.companyId,paymentIds.join(',')],write)).results; } });
}
function bankService(provided?: SqlDatabase,refundEvidence?:RefundBankEvidenceWitness,payrollEvidence?:PayrollOtherBankWitness) {
    let pending: Promise<SqlDatabase> | undefined;
    const db = (actor: WorkContext) => pending ??= resources(actor).then(runtime => {
        if (provided) {
            const owner = runtime.write as SqlDatabase & {
                assertActiveTransaction?: (db: SqlDatabase) => void;
            };
            if (!owner.assertActiveTransaction)
                throw new ApiError(503, 'TRANSACTION_OWNERSHIP_REQUIRED', 'Bank imports require an owned PostgreSQL transaction.');
            owner.assertActiveTransaction(provided);
        }
        return provided ?? runtime.write;
    });
    return createFinanceBank({ error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, digest: hash, ready: async (actor) => { await db(actor); }, replay: async (actor, key, operation, id, input) => {const result=await replayCommand(await db(actor), actor, key, operation, id, refundEvidence?refundBankEvidenceCommandInput(input as BankImportInput,refundEvidence):payrollEvidence?payrollOtherBankCommandInput(input as BankImportInput,payrollEvidence):input);return result?publicPayrollOtherBankResult(publicBankImportResult(result)):null;}, moneyScale: async (companyId, currency) => requireFinanceMoneyScale(await pending!, companyId, currency), functionalFx: async (actor, currency, baseCurrency, date) => confirmedFunctionalFxMicros(await db(actor), actor, currency, baseCurrency, date), account: async (actor, id) => nativeFinanceReadFirst<{
            currency: string;
            control_kind: string;
            base_currency: string;
        }>('finance_rd_fin5_bank_account', [id, actor.companyId], await db(actor)), commitImport: async ({ actor, input, key, id, opening, closing, amounts, closingFxRate, baseClosing, digest, now }) => {
            const write = await db(actor);
            const result={id,imported:input.rows.length,status:"imported",...(input.settlementPaymentId?{settlementPaymentId:input.settlementPaymentId}:{}),...(refundEvidence?{refundInstructionId:refundEvidence.instructionId,refundObligationId:refundEvidence.obligationId,bankTransactionId:`bankrow-${key}-0`}:{}),...(payrollEvidence?{payrollRunId:payrollEvidence.runId,kind:payrollEvidence.request.kind,liabilityAccountId:payrollEvidence.request.liabilityAccountId,bankTransactionId:`bankrow-${key}-0`}:{})};
            const receipt=refundEvidence?refundBankEvidenceStoredResult(result,refundBankEvidenceMarker({actor,input,key,id,opening,closing,amounts,closingFxRate,baseClosing,digest,now},refundEvidence)):payrollEvidence?payrollOtherBankStoredResult(result,{actor,input,key,id,opening,closing,amounts,closingFxRate,baseClosing,digest,now},payrollEvidence):result;
            return publicPayrollOtherBankResult(publicBankImportResult(await nativeFinanceCommit(write, actor, key, "finance.bank.import", refundEvidence?refundBankEvidenceCommandInput(input,refundEvidence):payrollEvidence?payrollOtherBankCommandInput(input,payrollEvidence):input, id, 1, receipt, 'collab_bank_import', [now, input.bankAccount, actor.companyId, id, actor.companyId, input.bankAccount, input.statementNumber, input.statementDate, opening, closing, closingFxRate, baseClosing, digest, actor.userId, now, input.rows.length, ...input.rows.flatMap((r, i) => [`bankrow-${key}-${i}`, id, actor.companyId, r.transactionDate, r.externalId, r.description ?? "", amounts[i], r.currency.toUpperCase()])], [
                nativeFinanceGuard('finance_guard_bank_duplicate_statement', key, 'duplicate-statement', [actor.companyId, input.bankAccount, input.statementNumber, digest]),
                ...input.rows.map((r, i) => nativeFinanceGuard('finance_guard_bank_external_id_new', key, `external-${i}`, [actor.companyId, input.bankAccount, r.externalId])),
                nativeFinanceGuard('finance_guard_bank_account_secondary_chart', key, "bank-account", [input.bankAccount, actor.companyId]),
            ])));
        }, commitReconciliation: async ({ actor, transactionId, input, key, now }) => {
            const write = await db(actor);
            const attachmentBinding = input.attachmentSetIds.length ? await prepareAttachmentBinding(write, actor, { attachmentSetIds: input.attachmentSetIds, bindingContract: { targetType: "finance_bank_transaction", bindingType: "finance_bank_reconciliation", contexts: [{ purposeKey: "reconciliation_workpaper", componentKind: "action", componentRef: "reconcile" }] }, targetId: transactionId, expectedTargetVersion: input.expectedVersion, commandId: key, bindingId: `${transactionId}:${input.expectedVersion + 1}` }) : null;
            // The native bank owner write carries command effects in this unit.
            await write.batch([
                ...(attachmentBinding?.guards ?? []),
                nativeFinanceGuard('finance_guard_bank_payment_match', key, "payment-match", [input.matchedId, transactionId, actor.companyId, input.expectedVersion]),
                nativeFinanceGuard('finance_guard_bank_already_matched', key, 'already-matched', [actor.companyId, input.matchedId]),
                nativeFinanceGuard('finance_guard_bank_group_unmatched', key, "group-already-matched", [input.matchedId, actor.companyId]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_44', [input.matchedId, transactionId]),
                ...(attachmentBinding?.steps ?? []),
                financeOwnerDecisionEffects(write).appendReviewedDecision({id:crypto.randomUUID(),commandId:key,recordId:transactionId,action:"finance.bank.reconcile",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:input.expectedVersion,inputDigest:await hash(input),createdAt:now}),
            ]);
            return { id: transactionId, status: "matched", version: input.expectedVersion + 1 };
        } });
}
function fxService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    const db = (actor: WorkContext, readOnly = false) => pending ??= resources(actor, readOnly).then(r => r.write);
    const journals = new Map<string, Awaited<ReturnType<typeof journalStatements>>>();
    return createFxRevaluation({ error: (...args) => new ApiError(...args), authorize: requirePermission, now: Date.now, id: () => crypto.randomUUID(), digest: hash, ready: async (actor, readOnly) => { await db(actor, readOnly); }, prior: async (actor, key, operation, input) => priorCommand(await db(actor), actor, key, operation, input), replay: async (actor, key, operation, id, input) => replayCommand(await db(actor), actor, key, operation, id, input), prepareJournal: async (actor, input, key, status) => { const write = await db(actor), plan = await journalPreparation(write)(actor, input, key, status); journals.set(plan.result.id, await journalStatements(write, actor, input, key, status, plan)); return plan; }, exposureChart: async (facts) => { const { chartId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin4_active_chart_row', [chartId, actor.companyId], write); },
        exposureRows: async (facts) => {
            const { period, actor, chartId, chart } = facts;
            const write = await db(actor);
            return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin5_fx_exposure_rows', [period.end_date, period.end_date, period.end_date, actor.companyId, chartId, chart.base_currency, period.end_date], write)).results;
        },
        workspacePeriod: async (facts) => { const { periodId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin4_period_row', [periodId, actor.companyId], write); },
        workspaceCurrencies: async (facts) => { const { actor, period } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin5_fx_currencies', [actor.companyId, period.end_date], write)).results; },
        workspaceAccounts: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin3_other_accounts', [actor.companyId], write)).results; },
        workspaceRuns: async (facts) => { const { actor, periodId } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin2_fx_runs', [actor.companyId, periodId], await db(actor))).results; },
        openPeriod: async (facts) => { const { input, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin_open_period', [input.periodId, actor.companyId], await db(actor)); },
        validAdjustmentAccounts: async (facts) => { const { actor, input, calculated } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_adjustment_accounts',[actor.companyId, input.chartId, calculated.chart.base_currency, input.gainAccountId, input.lossAccountId],write)).results; },
        commitPreparation: async (facts) => {
            const { actor, key, input, output, runId, calculated, rates, now } = facts;
            const write = await db(actor);
            return saveCommand(write, actor, key, "finance.fx-revaluation.prepare", input, output, [
                nativeFinanceGuard('finance_guard_period_open_end_date', key, 'period', [input.periodId, actor.companyId, input.entryDate]),
                nativeFinanceGuard('finance_guard_fx_run_posted', key, 'posted-run', [input.periodId, input.chartId]),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_45', [runId, actor.companyId, input.chartId, input.periodId, input.entryDate, calculated.chart.base_currency, JSON.stringify(rates), calculated.sourceHash, input.gainAccountId, input.lossAccountId, input.proof, actor.userId, now, now]),
                ...await Promise.all(calculated.exposures.map(async (row, index) => nativeFinanceOwnerWrite(write, actor, 'finance_stmt_46', [`${runId}-${index}`, runId, row.invoiceId, row.kind, row.currency, row.controlAccountId, row.transactionOutstanding, row.priorBase, row.revaluedBase, row.adjustment, row.rateMicros]))),
            ]);
        },
        decidedRun: async (facts) => { const { runId, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin3_fx_run_period', [runId, actor.companyId], write); },
        commitReject: async (facts) => { const { actor, key, input, runId, now } = facts; const write = await db(actor); return nativeFinanceCommit(write, actor, key, "finance.fx-revaluation.reject", input, runId, 2, { id: runId, status: "rejected", version: 2 }, 'finance_stmt_47', [input.proof, actor.userId, now, runId], [nativeFinanceGuard('finance_guard_fx_run_prepared_simple', key, "run", [runId, actor.companyId, actor.userId]), financeOwnerDecisionEffects(write).appendRetainedLayoutDecision({id:crypto.randomUUID(),commandId:key,recordId:runId,action:"finance.fx-revaluation.reject",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:1,inputDigest:await hash(input),createdAt:now})]); },
        runPeriod: async (facts) => { const { run, actor } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin3_period_by_id', [run.period_id], write); },
        commitApproval: async (facts) => {
            const { actor, key, input, runId, journal: plan, gain, loss, run, calculated, now } = facts;
            const write = await db(actor);
            const journal = plan ? journals.get(plan.result.id)! : null;
            return nativeFinanceCommandCommit(write, actor, key, "finance.fx-revaluation.approve", input, runId, 2, { id: runId, status: "posted", version: 2, journalId: journal?.result.id ?? null, gain: minorToDecimal(gain), loss: minorToDecimal(loss) }, [
                nativeFinanceGuard('finance_guard_fx_run_prepared', key, 'run', [runId, actor.companyId, actor.userId]),
                nativeFinanceGuard('finance_guard_fx_run_posted', key, "posted-run", [run.period_id, run.chart_id]),
                ...calculated.exposures.map((row, index) => nativeFinanceGuard('finance_guard_invoice_outstanding_equal', key, `invoice-${index}`, [row.invoiceId, actor.companyId, row.version, row.transactionOutstanding])),
                ...(journal?.steps ?? []),
                ...await Promise.all(calculated.exposures.map(async row => nativeFinanceOwnerWrite(write, actor, 'finance_stmt_48', [row.adjustment, now, row.invoiceId]))),
                await nativeFinanceOwnerWrite(write, actor, 'finance_stmt_49', [journal?.result.id ?? null, input.proof, actor.userId, now, runId]),
                financeOwnerDecisionEffects(write).appendRetainedLayoutDecision({id:crypto.randomUUID(),commandId:key,recordId:runId,action:"finance.fx-revaluation.approve",actorId:actor.userId,assignmentId:actor.assignmentId,reviewedVersion:1,inputDigest:await hash(input),createdAt:now}),
            ]);
        } });
}
function closeService(provided?: SqlDatabase) {
    let pending: Promise<SqlDatabase> | undefined = provided ? Promise.resolve(provided) : undefined;
    const db = (actor: WorkContext) => pending ??= resources(actor).then(r => r.write);
    return createFinanceCloseRead({ digest: hash, vatEvidence: async (actor, date) => calculateVatCloseEvidence(await db(actor), actor, date), controlAccounts: async (facts) => { const { actor } = facts; const write = await db(actor); return (await nativeFinanceReadAll<FinanceRow>('finance_rd_fin4_control_accounts', [actor.companyId], write)).results; },
        primaryBookAccount: async (facts) => {
            const { actor, accountId, period } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<{ primary_account_id: string }>('finance_rd_fin3_book_mapping', [actor.companyId, accountId, period.end_date], write);
        },
        ledgerSigned: async (facts) => { const { actor, accountId, period } = facts; const write = await db(actor); return Number(await nativeFinanceReadScalarFirst<number>('finance_rd_fin4_ledger_signed', [actor.companyId, accountId, period.end_date], write, "value") ?? 0); },
        bankClosing: async (facts) => { const { actor, sourceAccountId, period } = facts; const write = await db(actor); return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin4_bank_closing', [actor.companyId, sourceAccountId, period.end_date], write); },
        subledgerClosing: async (facts) => {
            const { actor, period, account, kind, sourceAccountId } = facts;
            const write = await db(actor);
            return nativeFinanceReadFirst<FinanceRow>('finance_rd_fin5_close_subledger', [actor.companyId, period.end_date, account.base_currency, period.id, kind, sourceAccountId], write);
        },
        });
}

export async function createManufacturingPostingChart(actor:WorkContext,raw:unknown,key:string){const request=manufacturingPostingChartSchema.parse(raw);return withManufacturingPostingPrerequisiteCommand(actor,'chart',request,key,tx=>configurationService(tx,request).createChart(actor,request.input,key));}
export async function createManufacturingPostingAccount(actor:WorkContext,raw:unknown,key:string){const request=manufacturingPostingAccountSchema.parse(raw);return withManufacturingPostingPrerequisiteCommand(actor,'account',request,key,tx=>configurationService(tx,request).createAccount(actor,request.input,key));}
export async function createManufacturingPostingPeriod(actor:WorkContext,raw:unknown,key:string){const request=manufacturingPostingPeriodSchema.parse(raw);return withManufacturingPostingPrerequisiteCommand(actor,'period',request,key,tx=>configurationService(tx,request).createPeriod(actor,request.input,key));}

import {posStartupChartSchema,posStartupAccountSchema,posStartupPeriodSchema} from '@erpx/finance-server/domain/pos-startup-prerequisites';
import {withPosStartupPrerequisiteCommand} from '@erpx/finance-server/adapters/pos-startup-prerequisites';
export async function createPosStartupChart(actor:WorkContext,raw:unknown,key:string){const request=posStartupChartSchema.parse(raw);return withPosStartupPrerequisiteCommand(actor,'chart',request,key,tx=>configurationService(tx,request).createChart(actor,request.input,key));}
export async function createPosStartupAccount(actor:WorkContext,raw:unknown,key:string){const request=posStartupAccountSchema.parse(raw);return withPosStartupPrerequisiteCommand(actor,'account',request,key,tx=>configurationService(tx,request).createAccount(actor,request.input,key));}
export async function createPosStartupPeriod(actor:WorkContext,raw:unknown,key:string){const request=posStartupPeriodSchema.parse(raw);return withPosStartupPrerequisiteCommand(actor,'period',request,key,tx=>configurationService(tx,request).createPeriod(actor,request.input,key));}


/** Closed Payroll references retain the original Finance application, native IDs and receipts. */
export async function createPayrollPostingChart(actor:WorkContext,raw:unknown,key:string):Promise<PayrollPostingChartResult>{const request=payrollPostingChartSchema.parse(raw);return withPayrollPostingPrerequisiteCommand(actor,'chart',request,key,async tx=>{const result=await configurationService(tx,request).createChart(actor,request.input,key);if(result.version!==1)throw new ApiError(409,'PAYROLL_POSTING_SOURCE_CHANGED','The original chart receipt is incomplete.');return {...result,version:result.version};});}
export async function createPayrollPostingAccount(actor:WorkContext,raw:unknown,key:string):Promise<PayrollPostingAccountResult>{const request=payrollPostingAccountSchema.parse(raw);return withPayrollPostingPrerequisiteCommand(actor,'account',request,key,async tx=>{const result=await configurationService(tx,request).createAccount(actor,request.input,key);if(result.version!==1)throw new ApiError(409,'PAYROLL_POSTING_SOURCE_CHANGED','The original account receipt is incomplete.');return {...result,version:result.version};});}
export async function createPayrollPostingPeriod(actor:WorkContext,raw:unknown,key:string):Promise<PayrollPostingPeriodResult>{const request=payrollPostingPeriodSchema.parse(raw);return withPayrollPostingPrerequisiteCommand(actor,'period',request,key,async tx=>{const result=await configurationService(tx,request).createPeriod(actor,request.input,key);if(result.version!==0||result.state!=='open')throw new ApiError(409,'PAYROLL_POSTING_SOURCE_CHANGED','The original period receipt is incomplete.');return {...result,state:result.state,version:result.version};});}

/** Closed Expense references retain the original Finance application, native IDs and receipts. */
export async function createExpensePostingChart(actor:WorkContext,raw:unknown,key:string):Promise<ExpensePostingChartResult>{const request=expensePostingChartSchema.parse(raw);return withExpensePostingPrerequisiteCommand(actor,'chart',request,key,async tx=>{const result=await configurationService(tx,request).createChart(actor,request.input,key);if(result.version!==1)throw new ApiError(409,'EXPENSE_POSTING_SOURCE_CHANGED','The original chart receipt is incomplete.');return {...result,version:result.version};});}
export async function createExpensePostingAccount(actor:WorkContext,raw:unknown,key:string):Promise<ExpensePostingAccountResult>{const request=expensePostingAccountSchema.parse(raw);return withExpensePostingPrerequisiteCommand(actor,'account',request,key,async tx=>{const result=await configurationService(tx,request).createAccount(actor,request.input,key);if(result.version!==1)throw new ApiError(409,'EXPENSE_POSTING_SOURCE_CHANGED','The original account receipt is incomplete.');return {...result,version:result.version};});}
export async function createExpensePostingPeriod(actor:WorkContext,raw:unknown,key:string):Promise<ExpensePostingPeriodResult>{const request=expensePostingPeriodSchema.parse(raw);return withExpensePostingPrerequisiteCommand(actor,'period',request,key,async tx=>{const result=await configurationService(tx,request).createPeriod(actor,request.input,key);if(result.version!==0||result.state!=='open')throw new ApiError(409,'EXPENSE_POSTING_SOURCE_CHANGED','The original period receipt is incomplete.');return {...result,state:result.state,version:result.version};});}
