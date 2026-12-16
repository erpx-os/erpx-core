import {withSupplierBillPurchasedRead,supplierBillPurchaseAccess} from "@erpx/procurement-server/adapters/bill-purchases";
import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeProcurementStatement } from '@erpx/procurement-ui/public/native/native-procurement-command';
import type {invoiceFromDeliverySchema} from '@erpx/commerce-server/public/commerce';
import type {z} from "zod";
import {stageSupplierBillReceiptLinks} from "@erpx/commerce-server/public/supplier-bill-receipts";
import {nativeSupplierBillNotification} from "./native-supplier-bill-notification";
import {nativeProcurementReadAll,nativeProcurementReadFirst,nativeProcurementGuard} from "./native-procurement-read";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {samePerson} from "@erpx/platform-contracts/iam";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {requirePermission} from "@erpx/identity-access-server/public/iam-permissions";
import {resolveFlow} from '@erpx/workflow-server/public/flow-routing';
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {BusinessRuleError} from "@erpx/platform-shared-server/index";
import {createSupplierBillApplication,type BillPorts} from "@erpx/procurement-server/application/supplier-bills";
import type {BillRow as Row} from "@erpx/procurement-server/domain/supplier-bills";
const args=(actor:WorkContext)=>[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
function event(db:SqlDatabase,actor:WorkContext,id:string,key:string,nextVersion:number,action:string,note:string,now:number){return nativeProcurementStatement('procurement_stmt_1', { now: Date.now() }).bind(`bill-event-${key}`,id,nextVersion,action,actor.userId,note,now);}
function application(actor:WorkContext,provided?:SqlDatabase){
 let resource:Promise<SqlDatabase>|null=null;const database=()=>provided?Promise.resolve(provided):resource??=holdingResources(actor.holdingId).then(x=>x.write);
 const ports:BillPorts<SqlStatement>={clock:{now:()=>Date.now()},companyId:actor.companyId,userId:actor.userId,canRead:hasPermission(actor,'finance.read'),canWrite:hasPermission(actor,'finance.write'),canApprove:hasPermission(actor,'finance.approve'),canCommerceRead:hasPermission(actor,'commerce.read'),samePerson:(id)=>samePerson(actor,id),
 async authorizeRead(){requirePermission(actor,'finance.read');},async authorizeWrite(){requirePermission(actor,'finance.write');},async authorizeCommerceRead(){requirePermission(actor,'commerce.read');},
 bill:async(id)=>{const write=await database();
  return nativeProcurementReadFirst<Row>('procurement_rd_supplier_bill_point',[id,...args(actor)],write);
},workspace:async()=>{const write=await database();
  return (await nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_workspace',args(actor),write)).results;
},captureOptions:async()=>{const write=await database();
  const receipts = (await nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_capture_options',[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],write)).results;
  if (!receipts.length) return { fulfillments: [], lines: [], currency: null };
  const ids = receipts.map(receipt => String(receipt.id));
  const lines = (await nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_receipt_lines',[ids.join(',')],write)).results;
  return { fulfillments: receipts, lines, currency: String(receipts[0].order_currency) };
},detail:async(bill)=>{const write=await database(),id=String(bill.id);
  const [lines, receipts, events, accounts] = await Promise.all([
    nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_detail_lines',[id],write),
    nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_detail_receipts',[id],write),
    nativeProcurementReadAll<Row>('procurement_rd_bill_match_events',[id],write),
    nativeProcurementReadAll<Row>('procurement_rd_supplier_bill_expense_accounts',[actor.companyId,bill.chart_id],write),
  ]);
  const flow = hasPermission(actor, "commerce.read")
    ? await (await import("@erpx/workflow-server/public/flow-routing")).resolveFlow(write, actor, "order", String(bill.order_id))
    : null;
return {lines:lines.results,receipts:receipts.results,events:events.results,accounts:accounts.results,invoicingUserId:flow?.steps.find(step=>step.key==='invoicing')?.primary?.userId??null};
},
 receiptHistory:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_bill_match_receipt_history',[id],await database()),
 matchingRequired:async()=>!!await nativeProcurementReadFirst('procurement_rd_invoice_policy_matching_required',[actor.companyId],await database()),
 billReceipts:async(id)=>(await nativeProcurementReadAll<Row>('procurement_rd_bill_match_receipts',[id],await database())).results,
 stageInvoice:async(h)=>{const db=await database(),bill=h.bill,nextVersion=Number(bill.version)+1;
 const steps:SqlStatement[]=[nativeProcurementGuard(db,h.key,'supplier-bill-handoff','procurement_rd_supplier_bill_handoff_guard',[bill.id,actor.companyId,h.fulfillment.id,h.matchVersion])];
 for(const [index,receipt]of h.receipts.entries())steps.push(nativeProcurementGuard(db,h.key,`supplier-bill-receipt-${index}`,'procurement_rd_supplier_bill_receipt_guard',[receipt.id,bill.id]));
 steps.push(stageSupplierBillReceiptLinks(db,String(bill.id),h.invoiceId),nativeProcurementStatement('procurement_stmt_2', { now: Date.now() }).bind(h.invoiceId,h.now,bill.id),event(db,actor,String(bill.id),h.key,nextVersion,'invoice-created',`Draft invoice ${h.invoiceId} prepared from ${h.receipts.length} receipt(s) for independent GL posting`,h.now),await nativeSupplierBillNotification(db,actor,String(bill.id),h.key));return steps;},
 billByInvoice:async(id)=>nativeProcurementReadFirst<Row>('procurement_rd_bill_by_invoice',[id,actor.companyId],await database()),
 stagePosting:async(h)=>{const db=await database(),bill=h.bill;return [nativeProcurementGuard(db,h.key,'supplier-bill-post','procurement_rd_supplier_bill_post_guard',[bill.id,bill.version,h.invoice.id]),nativeProcurementStatement('procurement_stmt_3', { now: Date.now() }).bind(h.now,bill.id),event(db,actor,String(bill.id),h.key,Number(bill.version)+1,'posted','Matched invoice and price variance posted to GL',h.now),await nativeSupplierBillNotification(db,actor,String(bill.id),h.key)];},
 workFacts:async(row)=>{const write=await database();
let latest:Row|null=null,eligible=0,primary:{userId:string;name:string}|null=null,flowBlocker:string|null=null;
 if(row.status==='returned')latest=await nativeProcurementReadFirst<Row>('procurement_rd_latest_bill_by_fulfillment',[row.fulfillment_id],write);
 if(row.status==='review')eligible=Number((await nativeProcurementReadFirst<{n:number}>('procurement_rd_supplier_bill_work_eligible',[actor.companyId,row.branch_id,row.department_id,row.created_by,row.created_by],write))?.n??null);
 else if(row.status!=='returned'||latest?.id===row.id&&latest.status==='returned'){const flow=await resolveFlow(write,actor,'order',String(row.order_id)),step=flow.steps.find(x=>x.key==='invoicing');primary=step?.primary?{userId:step.primary.userId,name:step.primary.name}:null;flowBlocker=step?.blocker??null;}
 return {latest,eligible,primary,flowBlocker};
},};return createSupplierBillApplication(ports);
}
async function invoke<T>(call:()=>Promise<T>):Promise<T>{try{return await call();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export const getSupplierBill=(a:WorkContext,id:string,provided?:SqlDatabase)=>withSupplierBillPurchasedRead(a,db=>invoke(()=>application(a,db).get(id)),provided,id);
export const supplierBillWorkspace=(a:WorkContext)=>withSupplierBillPurchasedRead(a,db=>invoke(()=>application(a,db).workspace()));
export const supplierBillCaptureOptions=(a:WorkContext)=>withSupplierBillPurchasedRead(a,db=>invoke(()=>application(a,db).captureOptions()));
export {nativeSupplierBillPolicy} from "./native-supplier-bill-policy-read";
export const supplierBillDetail=(a:WorkContext,id:string)=>withSupplierBillPurchasedRead(a,async(db,purchase)=>({...await invoke(()=>application(a,db).detail(id)),purchase}),undefined,id);
export const supplierBillInvoiceHandoff=(db:SqlDatabase,a:WorkContext,fulfillment:Row,input:z.infer<typeof invoiceFromDeliverySchema>,invoiceId:string,key:string)=>invoke(()=>application(a,db).invoiceHandoff(fulfillment,input,invoiceId,key));
export const matchedInvoicePosting=(db:SqlDatabase,a:WorkContext,invoice:Row,key:string)=>invoke(()=>application(a,db).invoicePosting(invoice,key));
export const supplierBillWork=async(a:WorkContext)=>{if(!hasPermission(a,"finance.read"))return [];const access=await supplierBillPurchaseAccess((await holdingResources(a.holdingId)).write,a);if(access&&!access.history)return [];const items=await invoke(()=>application(a).work());return access&&!access.settleExisting?items.map(item=>({...item,canAct:false,queue:"waiting" as const})):items;};
