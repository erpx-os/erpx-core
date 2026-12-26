import "server-only";
import {nativeFinanceLockEffect} from './native-finance-lock';
import {nativeFinanceGuard,nativeFinanceReadScalarFirst,nativeFinanceReadFirst,nativeFinanceReadAll} from './native-finance-read';

import { z } from "zod";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { samePerson } from "@erpx/platform-contracts/iam";
import { minorToDecimal } from "@erpx/platform-contracts/money";
import { calculateInvoiceLines } from "@erpx/finance-server/domain/finance-invoice-lines";
import { financeSalesDefaults } from '@erpx/collaboration-server/public/native/native-finance-sales-defaults';
import { salesInvoiceDraftSchema, salesDefaultsSchema, salesDefaultsDecisionSchema, salesQuerySchema, type SalesDefaults } from "@erpx/finance-server/domain/sales";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";

import {commerceSalesDocuments} from '@erpx/commerce-server/public/commerce-pages';
import { nativeSalesListRead, FINANCE_LANE5_RD_SALES_INVOICES_LIST, FINANCE_LANE5_RD_SALES_RECEIPTS_LIST } from './native-lane-5/client';
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {createInvoice} from '@erpx/finance-server/public/finance';
import {salesDefaultsReferences,withSalesPostingCommand} from '@erpx/finance-server/adapters/sales-posting-setup';
import { withFinancePurchasedCommand } from '@erpx/finance-server/adapters/purchase-boundary';
import {salesPostingDefaultsSchema,salesPostingDecisionSchema} from '@erpx/finance-server/domain/sales-posting-setup';
type Row = Record<string, string | number | null>;
async function database(actor: WorkContext, permission = "finance.read") { requirePermission(actor, permission); return (await holdingResources(actor.holdingId)).write; }
function companyAuthority(actor: WorkContext) { if (actor.branchId || actor.departmentId) throw new ApiError(403, "COMPANY_SCOPE_REQUIRED", "Use a Company Finance assignment for sales configuration."); }
const scopeArgs = (actor: WorkContext) => [actor.branchId, actor.departmentId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId];
const receiptScopeArgs = (actor: WorkContext) => [actor.branchId, actor.departmentId, ...scopeArgs(actor)];

export async function salesDefaultsWorkspace(actor:WorkContext){return salesDefaultsReferences(actor);}
async function validateDefaults(db: SqlDatabase, actor: WorkContext, input: z.infer<typeof salesDefaultsSchema>) {
  const ids = [input.receivableAccountId, input.revenueAccountId, ...(input.taxAccountId ? [input.taxAccountId] : [])];
  if (new Set(ids).size !== ids.length) throw new ApiError(422, "SALES_ACCOUNTS_INVALID", "Choose distinct receivable, revenue and VAT accounts.");
  const accounts = (await nativeFinanceReadAll<Row>(ids.length===3?'finance_rd_sales_default_accounts_three':'finance_rd_sales_default_accounts_two',[actor.companyId,input.chartId,input.currency,...ids],db)).results;
  const receivable = accounts.find(row => row.id === input.receivableAccountId), revenue = accounts.find(row => row.id === input.revenueAccountId), tax = accounts.find(row => row.id === input.taxAccountId);
  if (accounts.length !== ids.length || accounts.some(row => row.status !== "active" || row.chart_status !== "active") || receivable?.control_kind !== "receivable" || revenue?.category !== "revenue" || (input.taxAccountId && (tax?.category !== "liability" || tax?.control_kind !== "none")))
    throw new ApiError(422, "SALES_ACCOUNTS_INVALID", "Use active accounts on one Company ledger: trade receivables, revenue and output VAT.");
  return accounts;
}
async function prepareDefaults(tx:SqlDatabase,actor:WorkContext,input:z.infer<typeof salesDefaultsSchema>,key:string,request:unknown){
 const id=`sales-defaults-${key}`,previous=await replayCommand<{id:string;status:'draft';version:1}>(tx,actor,key,'finance.sales-defaults.prepare',id,request);if(previous)return previous;
 const accounts=await validateDefaults(tx,actor,input),now=Date.now();
 // The native owner write carries receipt/audit/outbox for this command.
 await tx.batch([
  ...await Promise.all(accounts.map((account,index)=>nativeFinanceGuard('finance_guard_active_account_version',key,`account-${index}`,[account.id,actor.companyId,account.version]).withContext({db:tx,companyId:actor.companyId}).planStatement())),
  await financeSalesDefaults(tx,actor.companyId).create({id,companyId:actor.companyId,chartId:input.chartId,currency:input.currency,receivableAccountId:input.receivableAccountId,revenueAccountId:input.revenueAccountId,taxAccountId:input.taxAccountId??null,reason:input.reason,userId:actor.userId,now}),
 ]);
 return {id,status:'draft' as const,version:1 as const};
}
async function decideDefaults(tx:SqlDatabase,actor:WorkContext,id:string,input:z.infer<typeof salesDefaultsDecisionSchema>,key:string,request:unknown){
 const previous=await replayCommand<{id:string;status:'approved'|'rejected';version:number}>(tx,actor,key,'finance.sales-defaults.decide',id,request);if(previous)return previous;
 const row=await nativeFinanceLockEffect('finance_lock_sales_defaults_rowu', [id,actor.companyId], tx).first<SalesDefaults>();
 if(!row||row.status!=='draft'||Number(row.version)!==input.expectedVersion)throw new ApiError(409,'VERSION_CONFLICT','Refresh the sales defaults before review.');
 if(samePerson(actor,row.created_by))throw new ApiError(403,'INDEPENDENT_APPROVER_REQUIRED','A different Finance approver must review these defaults.');
 await validateDefaults(tx,actor,{chartId:row.chart_id,currency:row.currency,receivableAccountId:row.receivable_account_id,revenueAccountId:row.revenue_account_id,taxAccountId:row.tax_account_id??undefined,reason:row.reason});
 const status=input.action==='approve'?'approved' as const:'rejected' as const,now=Date.now();
 // Native owner writes carry receipt/audit/outbox for this decision.
 await tx.batch([
  ...(status==='approved'?[await financeSalesDefaults(tx,actor.companyId).supersede({now,companyId:actor.companyId,currency:row.currency,userId:actor.userId})]:[]),
  await financeSalesDefaults(tx,actor.companyId).decide({status,userId:actor.userId,reason:input.reason,now,id}),
 ]);
 return {id,status,version:input.expectedVersion+1};
}
export async function prepareSalesDefaults(actor:WorkContext,raw:z.input<typeof salesDefaultsSchema>,key:string){
 const input=salesDefaultsSchema.parse(raw);return withSalesPostingCommand(actor,'defaults',input,key,tx=>prepareDefaults(tx,actor,input,key,input),true,`sales-defaults-${key}`);
}
export async function decideSalesDefaults(actor:WorkContext,id:string,raw:z.input<typeof salesDefaultsDecisionSchema>,key:string){
 const input=salesDefaultsDecisionSchema.parse(raw);return withSalesPostingCommand(actor,'decision',input,key,tx=>decideDefaults(tx,actor,id,input,key,input),true,id);
}
export async function prepareSalesPostingDefaults(actor:WorkContext,raw:unknown,key:string){
 const request=salesPostingDefaultsSchema.parse(raw);return withSalesPostingCommand(actor,'defaults',request,key,tx=>prepareDefaults(tx,actor,request.input,key,request),false,`sales-defaults-${key}`);
}
export async function decideSalesPostingDefaults(actor:WorkContext,id:string,raw:unknown,key:string){
 const request=salesPostingDecisionSchema.parse(raw);return withSalesPostingCommand(actor,'decision',request,key,tx=>decideDefaults(tx,actor,id,request.input,key,request),false,id);
}

export async function salesWorkspace(actor: WorkContext, raw: z.input<typeof salesQuerySchema>) {
  const db = await database(actor), query = salesQuerySchema.parse(raw);
  const start = query.startDate ?? "", end = query.endDate ?? "", common = [actor.companyId, ...scopeArgs(actor), query.q, query.q, start, start, end, end];
  const summary = await nativeFinanceReadAll<Row>('finance_rd_sales_workspace_summary', common, db);
  const received = await nativeFinanceReadAll<Row>('finance_rd_sales_workspace_received', [actor.companyId, ...receiptScopeArgs(actor), query.q, query.q, query.q, start, start, end, end], db);
  let page;
  if (query.tab === "quotations" || query.tab === "orders") {
    if (!hasPermission(actor, "commerce.read")) return { query, summary: summary.results, received: received.results, page: null, permissionRequired: "commerce.read" };
    page = await commerceSalesDocuments(actor, { view: query.tab === "quotations" ? "quote" : "sales", q: query.q, status: query.status, cursor: query.cursor, startDate: query.startDate, endDate: query.endDate });
  } else if (query.tab === "receipts") {
    page = await nativeSalesListRead<{ items: (Row & { id: string; page_key: string })[]; nextCursor: string | null; previousCursor: string | null; hasMore: boolean }>(FINANCE_LANE5_RD_SALES_RECEIPTS_LIST, actor, { branchId: actor.branchId, departmentId: actor.departmentId, q: query.q, status: query.status, startDate: start, endDate: end, currency: query.currency ?? null, queue: query.queue ?? null, cursor: query.cursor ?? null });
  } else {
    page = await nativeSalesListRead<{ items: (Row & { id: string; page_key: string })[]; nextCursor: string | null; previousCursor: string | null; hasMore: boolean }>(FINANCE_LANE5_RD_SALES_INVOICES_LIST, actor, { branchId: actor.branchId, departmentId: actor.departmentId, q: query.q, status: query.status, startDate: start, endDate: end, currency: query.currency ?? null, queue: query.queue ?? null, cursor: query.cursor ?? null });
  }
  return { query, summary: summary.results, received: received.results, page, permissionRequired: null };
}

export async function createSalesInvoiceDraft(actor: WorkContext, raw: z.input<typeof salesInvoiceDraftSchema>, key: string) {
  const db = await database(actor, "finance.write"); companyAuthority(actor); const input = salesInvoiceDraftSchema.parse(raw);
  const execute = async (tx: SqlDatabase) => {
    const previous = await replayCommand(tx, actor, key, "finance.sales-invoice.prepare", `invoice-${key}-invoice`, input); if (previous) return previous;
    const defaults = await nativeFinanceLockEffect('finance_lock_sales_defaults_rows', [actor.companyId,input.currency], tx).first<SalesDefaults>();
    if (!defaults) throw new ApiError(409, "SALES_DEFAULTS_REQUIRED", "Ask Finance to approve sales defaults for this currency.");
    await validateDefaults(tx, actor, { chartId: defaults.chart_id, currency: defaults.currency, receivableAccountId: defaults.receivable_account_id, revenueAccountId: defaults.revenue_account_id, taxAccountId: defaults.tax_account_id ?? undefined, reason: defaults.reason });
    const lines = input.lines.map(line => ({ ...line, accountId: defaults.revenue_account_id, taxAccountId: line.taxBps ? defaults.tax_account_id ?? undefined : undefined })), totals = calculateInvoiceLines(lines);
    const number = await nativeFinanceReadScalarFirst<string>('finance_rd_sales_document_number_inv',[actor.companyId, input.invoiceDate],tx,"number");
    const result = await createInvoice(actor, { kind: "receivable", partyId: input.partyId, invoiceNumber: number!, invoiceDate: input.invoiceDate, dueDate: input.dueDate, currency: input.currency, debitAccountId: defaults.receivable_account_id, creditAccountId: defaults.revenue_account_id, taxAccountId: defaults.tax_account_id ?? undefined, subtotal: totals.subtotal, tax: totals.tax, lines }, `${key}-invoice`, undefined, tx);
    // createInvoice owns its native command receipt in the caller transaction.
    return { ...result, number, total: minorToDecimal(totals.totalMinor), completionEvidence: { note: input.completionNote, confirmedBy: actor.userId, confirmedAt: Date.now(), invoiceRevision: 1 } };
  };
  return withFinancePurchasedCommand(actor, { key, operation: "finance.sales-invoice.prepare", purpose: "new-work", capability: "finance.accounting", alternativeCapabilities: ["finance.sales-posting"] }, tx => tx ? execute(tx) : financeTransaction(db, execute));
}

export async function invoiceSalesCompletion(actor: WorkContext, invoiceId: string) {
  const db = await database(actor);
  const receipt = await nativeFinanceReadFirst<{result_json:string}>('finance_rd_sales_completion_receipt', [invoiceId, actor.companyId, ...scopeArgs(actor)], db);
  return receipt ? (JSON.parse(receipt.result_json).completionEvidence ?? null) as { note: string; confirmedBy: string; confirmedAt: number; invoiceRevision: number } | null : null;
}
export async function invoiceCustomerReceipts(actor: WorkContext, invoiceId: string) {
  const db = await database(actor);
  return (await nativeFinanceReadAll<Row>('finance_rd_sales_customer_receipts', [invoiceId, actor.companyId, ...scopeArgs(actor)], db)).results;
}


