import "server-only";
import {executeWithNativeEffects} from "@erpx/workflow-server/public/native-workflow-evidence";
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import type {SupplierInvoiceCorrections,SupplierPaymentCorrectionSource} from "@erpx/finance-ui/lib/supplier-payment-correction";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {isTransactionalSqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses, checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-boundary-client";
import {financePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {financeSourceDocumentReadLocks,financeDocumentSourceGuards} from "@erpx/finance-server/adapters/document-purchases";
import {requireFinanceCurrentAuthority,withFinancePurchasedCommand} from "@erpx/finance-server/adapters/purchase-boundary";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/adapters/finance-transactions";
import {inFinanceSignatureParent} from '@erpx/finance-server/adapters/tax-signature-read-parent';
import { clearWorkflowCommandAssertions } from "@erpx/workflow-server/public/command-assertion-effects";
type Target={kind:"payment";id:string}|{kind:"create";invoiceId:string;correctionPaymentId:string};
type Operation=`finance.payment.${"create"|"approve"|"release"|"confirm"|"reverse"}`;
type Command={key:string;operation:Operation;bankTransactionId?:string};
type Source={id:string;invoice_id:string;bank_transaction_id:string;bank_account:string;currency:string;amount_minor:number;party_id:string;status:string;image:string};
async function source(database:SqlDatabase,actor:WorkContext,target:Target):Promise<Source|null>{
 const originalId=target.kind==="create"?target.correctionPaymentId:target.id;
 // This is only a necessary native shape probe, never source authority. A
 // controlled replacement has no original Supplier instruction of its own;
 // do not plan the full original/reversal proof for that impossible candidate.
 // Selected originals still run the complete exact proof below. The owned
 // command leases hold both relations; every final source read repeats this
 // probe and the actual receipt-root proof, without a cross-request cache.
 const originalCandidate=await nativeFinanceReadFirst('finance_rd_supplier_correction_original_probe',[originalId,actor.companyId],database);
 let value=originalCandidate?await nativeFinanceReadFirst<Source>('finance_rd_supplier_correction_source',[originalId,actor.companyId],database):null;
 if(value)return target.kind==="create"&&value.invoice_id!==target.invoiceId?null:value;
 if(target.kind!=="payment")return null;
 const created=await nativeFinanceReadFirst<{correction_id:string|null;invoice_id:string|null}>('finance_rd_supplier_correction_created_receipt',[actor.companyId,target.id,actor.companyId],database);
 if(!created?.correction_id||!created.invoice_id)return null;
 value=await source(database,actor,{kind:"create",invoiceId:created.invoice_id,correctionPaymentId:created.correction_id});if(!value||value.status!=="voided")return null;
 const payment=await nativeFinanceReadFirst('finance_rd_supplier_correction_payment_row',[target.id,actor.companyId,value.party_id,value.currency,value.bank_account,value.amount_minor,target.id,value.invoice_id,actor.companyId],database);
 return payment?{...value,image:JSON.stringify([value.image,payment])}:null;
}
const identity=(value:Source)=>JSON.stringify([value.id,value.invoice_id,value.bank_transaction_id,value.bank_account,value.currency,value.amount_minor,value.party_id]);
/** The original supplier instruction and bank observation are retained. Only
 * its real reversal can anchor the normal independent controlled correction. */
export async function withSupplierPaymentCorrection<Result>(actor:WorkContext,target:Target,command:Command,run:(database?:SqlDatabase)=>Promise<Result>,fallback:()=>Promise<Result>,owned?:SqlDatabase){
 if(owned){const ownership=(await holdingResources(actor.holdingId)).write as SqlDatabase&{assertActiveTransaction?:(database:SqlDatabase)=>void};if(!ownership.assertActiveTransaction)throw new ApiError(503,'TRANSACTION_OWNERSHIP_REQUIRED','Supplier correction requires the original Holding transaction.');ownership.assertActiveTransaction(owned);}
 const mode=await financePackageEnforcementMode();if(mode!=="enforced"&&target.kind!=="create")return owned?withFinancePurchasedCommand(actor,{key:command.key,operation:command.operation,purpose:"settle-existing",capability:"finance.banking"},run,owned):fallback();
 const owner=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"TRANSACTION_REQUIRED","Supplier correction requires its original Holding transaction.");
 const execute=async(database:SqlDatabase)=>{
  await executeWithNativeEffects(database,await financeSourceDocumentReadLocks(database,actor.companyId,true,"supplier-correction"),{db:database,companyId:actor.companyId});
  const receipt=await nativeFinanceReadFirst<{result_json:string}>('finance_rd_supplier_correction_receipt_replay',[command.key,command.operation,actor.userId,actor.companyId],database),purpose=receipt?"history" as const:"settle-existing" as const;
  await requireFinanceCurrentAuthority(database,actor,`supplier-correction:${crypto.randomUUID()}`);
  const purchases=await readPurchasedAccesses(database,mode,actor.companyId,["finance.banking","finance.inventory-valuation"]);
  if(target.kind!=="create"&&purchases["finance.banking"].codes[purpose]==="GRANTED")return {handled:false as const};
  const before=await source(database,actor,target);
  if(!before){if(target.kind==="create")throw new ApiError(422,"SUPPLIER_CORRECTION_SOURCE_REQUIRED","Choose the original reversed supplier payment and its actual purchasing invoice.");return {handled:false as const};}
  if(actor.branchId||actor.departmentId)throw new ApiError(403,"COMPANY_TREASURY_REQUIRED","Use the original Company Finance assignment for this supplier correction.");
  if(target.kind==="create"&&before.status!=="voided")throw new ApiError(409,"SUPPLIER_CORRECTION_SOURCE_REQUIRED","Reverse the original supplier payment through independent Finance review first.");
  const capability=purchases["finance.banking"].codes[purpose]==="GRANTED"?"finance.banking":"finance.inventory-valuation";
  await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose});
  if(command.bankTransactionId&&command.bankTransactionId!==before.bank_transaction_id)throw new ApiError(422,"SUPPLIER_CORRECTION_BANK_SOURCE_INVALID","Use the retained bank observation from this exact original supplier payment.");
  if(target.kind==="create"&&!receipt){
   const bank=await nativeFinanceReadFirst('finance_rd_supplier_correction_bank_probe',[before.bank_transaction_id,actor.companyId,before.currency,-before.amount_minor],database);
   const pending=await nativeFinanceReadFirst('finance_rd_supplier_correction_pending_probe',[actor.companyId,actor.companyId,before.id],database);
   if(!bank||pending)throw new ApiError(409,"SUPPLIER_CORRECTION_ALREADY_PREPARED","Review the existing controlled correction or the original bank observation before preparing another one.");
  }
  const result=await withFinancePurchasedCommand(actor,{key:command.key,operation:command.operation,purpose:"settle-existing",capability},run,database);
  await flushFinanceDeferredEffects(database);
  const after=await source(database,actor,target);if(!after||identity(after)!==identity(before))throw new ApiError(409,"SUPPLIER_PAYMENT_CORRECTION_SOURCE_CHANGED","The original supplier payment or purchasing source changed during this correction.");
  const guard=`supplier-correction-final:${crypto.randomUUID()}`;await requireFinanceCurrentAuthority(database,actor,guard);await executeWithNativeEffects(database,[...(await financeDocumentSourceGuards(database,actor,"invoice",after.invoice_id,"finance.inventory-valuation",guard)),clearWorkflowCommandAssertions(database,guard)],{db:database,companyId:actor.companyId});
  if(target.kind==="create"){
   const captured=await nativeFinanceReadFirst('finance_rd_supplier_correction_captured_payment',[command.key,actor.userId,actor.companyId,before.id,before.invoice_id,actor.companyId,before.party_id,before.currency,before.bank_account,before.amount_minor],database);
   if(!captured)throw new ApiError(422,"SUPPLIER_CORRECTION_AMOUNT_MISMATCH","Retain the exact original supplier, bank account, currency and amount for this correction.");
  }
  if((await source(database,actor,target))?.image!==after.image)throw new ApiError(409,"SUPPLIER_PAYMENT_CORRECTION_SOURCE_CHANGED","The original supplier correction changed before commit.");
  return {handled:true as const,result};
 };
 if(owned){
  const resolved=await execute(owned);return resolved.handled?resolved.result:withFinancePurchasedCommand(actor,{key:command.key,operation:command.operation,purpose:'settle-existing',capability:'finance.banking'},run,owned);
 }
 const resolved=await(command.operation==='finance.payment.confirm'?inFinanceSignatureParent(owner,actor,{key:command.key,operation:'finance.payment.confirm',signatureSource:'supplier-correction'},execute):owner.transaction(execute));
 return resolved.handled?resolved.result:fallback();
}
export async function supplierPaymentCorrectionPurchase(database:SqlDatabase,actor:WorkContext,target:{kind:"payment";id:string}){
 const mode=await financePackageEnforcementMode();if(mode==="disabled")return undefined;const value=await source(database,actor,target);if(!value)return undefined;
 await requireFinanceCurrentAuthority(database,actor,`supplier-correction-read:${crypto.randomUUID()}`);const access=(await readPurchasedAccesses(database,mode,actor.companyId,["finance.inventory-valuation"]))["finance.inventory-valuation"];
 return {capability:"finance.inventory-valuation" as const,settleExisting:access.settleExisting,history:access.history,revision:access.revision};
}
export async function supplierInvoiceCorrections(actor:WorkContext,invoiceId:string):Promise<SupplierInvoiceCorrections|undefined>{
 const database=(await holdingResources(actor.holdingId)).write,mode=await financePackageEnforcementMode();if(mode==="disabled"||actor.branchId||actor.departmentId)return undefined;
 await requireFinanceCurrentAuthority(database,actor,`supplier-invoice-correction:${crypto.randomUUID()}`);
 const accesses=await readPurchasedAccesses(database,mode,actor.companyId,["finance.inventory-valuation","finance.banking"]),access=accesses["finance.inventory-valuation"];if(!access.history&&!accesses["finance.banking"].history)return undefined;
 const candidates=(await nativeFinanceReadAll<{id:string;amount_minor:number;bank_account:string;payment_number:string;bank_account_label:string;bank_reference:string;eligible:boolean|null}>('finance_rd_supplier_correction_candidates',[invoiceId,actor.companyId],database)).results;
 if(!candidates.length)return undefined;
 const sources:SupplierPaymentCorrectionSource[]=candidates.filter(row=>row.eligible===true).map(row=>({paymentId:row.id,paymentNumber:row.payment_number,amountMinor:Number(row.amount_minor),bankAccountId:row.bank_account,bankAccountLabel:row.bank_account_label,bankReference:row.bank_reference}));
 const prepared=(await nativeFinanceReadAll<{id:string;payment_number:string;status:string;original_id:string}>('finance_rd_supplier_correction_prepared',[actor.companyId,actor.companyId,invoiceId,candidates.map(row=>row.id).join(','),invoiceId],database)).results.map(row=>({paymentId:row.id,paymentNumber:row.payment_number,status:row.status,originalPaymentId:row.original_id}));
 return {capability:"finance.inventory-valuation",settleExisting:access.settleExisting,history:access.history,revision:access.revision,sources,prepared};
}
/** Compatibility for the original single-anchor presentation contract. */

/** Internal Finance reader composition returns only the exact already-owned
 * invoice and retained bank IDs for its existing normal payment workspace. */
export async function supplierPaymentCorrectionSourceIds(database:SqlDatabase,actor:WorkContext,id:string){const value=await source(database,actor,{kind:"payment",id});return value?{invoiceId:value.invoice_id,bankTransactionId:value.bank_transaction_id}:null;}
