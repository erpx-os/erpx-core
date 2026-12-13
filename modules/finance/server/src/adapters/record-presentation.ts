import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import {posInitialStockJournalMarked} from '@erpx/finance-server/adapters/pos-initial-stock-journal-sources';
import {resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {withManufacturingInitialStockJournalRead} from '@erpx/finance-server/adapters/manufacturing-initial-stock-journal-read';
import {manufacturingInitialStockJournalMarked} from '@erpx/finance-server/adapters/manufacturing-initial-stock-journal-sources';
import "server-only";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {financeDocumentFlowAccess,requireFinanceDocumentHistory,financeProductDocumentRecord,type FinanceDocumentKind} from "@erpx/finance-server/adapters/document-purchases";
import {financeSourceAccess} from "@erpx/finance-server/adapters/source-purchases";
import {requireFinanceCurrentAuthority} from "@erpx/finance-server/adapters/purchase-boundary";
import {documentFlow} from "@erpx/workflow-server/public/document-flow";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {getInvoice} from '@erpx/finance-server/public/finance-invoice-read';
import {journalDetail} from "@erpx/finance-server/adapters/ledger";
import {getRefund} from "@erpx/finance-server/adapters/refunds";
import type {LedgerRow} from "@erpx/finance-server/domain/ledger";
import type {FinanceRow} from "@erpx/finance-server/domain/finance";

/** A record page needs references for that book, not every financial record and
 * company-wide statements from the full register workspace. */
async function references(db:SqlDatabase,actor:WorkContext,chartId:string){
 const chart=await nativeFinanceReadFirst<LedgerRow>('finance_rd_chart_image',[chartId,actor.companyId],db);
 if(!chart)throw new ApiError(404,"CHART_NOT_FOUND","The record's book is unavailable.");
 const [accounts,periods,dimensions,dimensionValues]=await Promise.all([
  nativeFinanceReadAll<FinanceRow>('finance_rd_record_account_list',[chartId,actor.companyId],db),
  nativeFinanceReadAll<FinanceRow>('finance_rd_record_period_list',[actor.companyId],db),
  nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_dimensions',[actor.companyId],db),
  nativeFinanceReadAll<LedgerRow>('finance_rd_ledger_dimension_values',[actor.companyId],db),
 ]);
 return {chart,accounts:accounts.results,periods:periods.results,dimensions:dimensions.results,dimensionValues:dimensionValues.results};
}
export async function journalRecordWorkspace(actor:WorkContext,id:string){
 return withManufacturingInitialStockJournalRead(actor,id,async db=>{const detail=await journalDetail(actor,id,db);return {...detail,...await references(db,actor,String(detail.journal.chart_id))};});
}
export async function invoiceRecordWorkspace(actor:WorkContext,id:string){
 const db=(await holdingResources(actor.holdingId)).write,detail=await getInvoice(actor,id,db);
 const account=await nativeFinanceReadFirst<{chart_id:string}>('finance_rd_account_chart_id',[detail.invoice.debit_account_id,actor.companyId],db);
 if(!account)throw new ApiError(404,"ACCOUNT_NOT_FOUND","The invoice account is unavailable.");
 const refs=await references(db,actor,account.chart_id);
 const parties=await nativeFinanceReadAll<FinanceRow>('finance_rd_record_presentation_parties',[actor.companyId,detail.invoice.party_id,detail.invoice.status==="draft"&&detail.invoice.source_type==="standalone"],db);
 return {...detail,options:{charts:[refs.chart],accounts:refs.accounts,periods:refs.periods,parties:parties.results,invoices:[] as FinanceRow[]}};
}

/** Read-only route context, never an acting authority or a command grant. */
export type FinanceProductPresentationOptions={strictProduct?:true};
async function strictProductRecord(db:SqlDatabase,actor:WorkContext,kind:FinanceDocumentKind,id:string){
 await requireFinanceCurrentAuthority(db,actor,`finance-product-presentation:${crypto.randomUUID()}`);
 const version=actor.authority?.assignmentVersion??actor.iam?.queuedAssignmentVersion??await nativeFinanceReadFirst<number>('finance_rd_assignment_version',[actor.assignmentId,actor.userId,actor.companyId,actor.role],db);
 const record=typeof version==="number"?await financeProductDocumentRecord(db,{companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,userId:actor.userId,assignmentId:actor.assignmentId,assignmentVersion:version,role:actor.role},{kind,id}):null;
 if(!record)throw new ApiError(404,"FINANCE_RECORD_NOT_FOUND","The financial source record is unavailable.");
 return record;
}
export async function financeDocumentPresentationAccess(actor:WorkContext,kind:FinanceDocumentKind,id:string,options:FinanceProductPresentationOptions={}){
 const initialOwner=(await holdingResources(actor.holdingId)).write;if(kind==='journal'&&(await manufacturingInitialStockJournalMarked(initialOwner,actor.companyId,id)||await posInitialStockJournalMarked(initialOwner,actor.companyId,id)))return withManufacturingInitialStockJournalRead(actor,id,async()=>({sourceOnly:true,historyOnly:true}));
 if(options.strictProduct){const db=(await holdingResources(actor.holdingId)).write,source=await strictProductRecord(db,actor,kind,id),capability=kind==="payment"||kind==="refund"||kind==="supplier-batch"?"finance.banking":"finance.accounting",access=(await readPurchasedAccesses(db,"enforced",actor.companyId,[capability]))[capability];return {sourceOnly:source.capability!==capability,historyOnly:!access.settleExisting};}
 if(await financePackageEnforcementMode()!=="enforced")return {sourceOnly:false,historyOnly:false};
 const db=(await holdingResources(actor.holdingId)).write,capability=kind==="payment"||kind==="refund"||kind==="supplier-batch"?"finance.banking":"finance.accounting",access=(await financeSourceAccess(db,actor,[capability]))[capability];
 if(!access.history)await requireFinanceDocumentHistory(db,actor,kind,id);
 return {sourceOnly:!access.history,historyOnly:!access.settleExisting};
}
/** A parallel document slot must not require the entire financial register or
 * serialize unrelated rows to construct its background on a hard reload. */
export async function financeSourceDocumentBackdrop(actor:WorkContext,kind:FinanceDocumentKind,id:string,options:FinanceProductPresentationOptions={}){
 if(kind==='journal'&&(await manufacturingInitialStockJournalMarked((await holdingResources(actor.holdingId)).write,actor.companyId,id)||await posInitialStockJournalMarked((await holdingResources(actor.holdingId)).write,actor.companyId,id)))return withManufacturingInitialStockJournalRead(actor,id,async database=>{
  const row=await nativeFinanceReadFirst<{id:string;number:string;date:string;status:string;version:number}>('finance_rd_record_presentation_journal_point', [id,actor.companyId], database);
  if(!row)throw new ApiError(404,'FINANCE_RECORD_NOT_FOUND','The financial source record is unavailable.');return {kind,...row};
 });
 if(options.strictProduct){const db=(await holdingResources(actor.holdingId)).write,source=await strictProductRecord(db,actor,kind,id),capability=kind==="payment"||kind==="refund"||kind==="supplier-batch"?"finance.banking":"finance.accounting";if(source.capability===capability)return null;if(source.summary)return {kind,...source.summary};}
 if(!(await financeDocumentPresentationAccess(actor,kind,id,options)).sourceOnly)return null;
 if(kind==="refund"){const record=await getRefund(actor,id);return {kind,id,number:String(record.return_number),date:String(record.return_date),status:String(record.status),version:Number(record.version)};}
 if(kind==="supplier-batch"){const record=await (await import("@erpx/procurement-server/public/supplier-payments")).getSupplierBatch(actor,id);return {kind,id,number:String(record.id),date:String(record.planned_date),status:String(record.status),version:Number(record.version)};}
 const db=(await holdingResources(actor.holdingId)).write;
 const pointKind=kind==="invoice"?'finance_rd_record_presentation_invoice':kind==="journal"?'finance_rd_record_presentation_journal_point':'finance_rd_record_presentation_payment';
 const record=await nativeFinanceReadFirst<{id:string;number:string;date:string;status:string;version:number}>(pointKind,[id,actor.companyId],db);
 if(!record)throw new ApiError(404,"FINANCE_RECORD_NOT_FOUND","The financial source record is unavailable.");
 return {kind,...record};
}
export async function financeDocumentFlow(actor:WorkContext,kind:"invoice"|"journal",id:string){
 if(kind==='journal'&&(await manufacturingInitialStockJournalMarked((await holdingResources(actor.holdingId)).write,actor.companyId,id)||await posInitialStockJournalMarked((await holdingResources(actor.holdingId)).write,actor.companyId,id)))return withManufacturingInitialStockJournalRead(actor,id,async database=>({...await resolveFlow(database,actor,'journal',id),canAct:false,canManage:false}));
 const db=(await holdingResources(actor.holdingId)).write;const access=await financeDocumentFlowAccess(db,actor,kind,id),flow=await documentFlow(actor,kind,id);
 return access.settleExisting?flow:{...flow,canAct:false,canManage:false};
}
