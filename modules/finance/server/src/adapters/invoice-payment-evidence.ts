import { nativeFinanceReadFirst } from './native-finance-read';
import {rejectNativeServiceInvoicePaymentEvidence} from './native-service-invoice-payment-evidence';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {getInvoice} from '@erpx/finance-server/public/finance-invoice-read';
import {createNativeFlowReader}from '@erpx/workflow-server/public/flow-reader';
// getInvoice retains the invoice's source/history gate. The existing invoice
// workflow branch has no additional History or decoration step.
const invoiceFlow=createNativeFlowReader('invoice',{requireHistory:async()=>{},decorate:view=>view});
import { ApiError } from "@erpx/platform-runtime-server/public/http";

export async function invoicePaymentOwner(db:SqlDatabase,actor:WorkContext,id:string,editable=false) {
  // This source marker only chooses the authoritative runtime. It grants no
  // permission and never becomes an HTTP success guard in this transaction.
  const marker=await nativeFinanceReadFirst<{native:boolean}>('finance_rd_invoice_payment_native_marker', [id], db);
  if(!marker||typeof marker.native!=='boolean')throw new ApiError(503,'INVOICE_OWNER_UNAVAILABLE','The invoice owner could not be verified.');
  if(marker.native)return rejectNativeServiceInvoicePaymentEvidence(actor,id);
  const {invoice}=await getInvoice(actor,id,db);
  if(invoice.kind!=="payable")throw new ApiError(422,"PAYABLE_REQUIRED","Payment slips belong to supplier bills.");
  if(editable){
    const flow=await invoiceFlow(db,actor,id);
    if(!["posted","partially_paid"].includes(String(invoice.status))||!flow.canAct)throw new ApiError(403,"TREASURY_REQUIRED",flow.blocker??"The independent assigned Finance payer must attach payment evidence.");
  }
  return invoice;
}
