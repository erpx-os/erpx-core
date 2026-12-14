import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {supplierBillOwnerPredicate} from "@erpx/procurement-server/adapters/bill-source-sql";
import {nativeProcurementFragment} from "./native-procurement-read";

/** Purchase-clock EXISTS fragment per production alias, planned in Rust
 * (procurement_frag_purchase_clock_*); any other alias fails closed like
 * the native read bridge. */
const PURCHASE_CLOCK_FRAGMENTS:Readonly<Record<string,string>>={
 o:"procurement_frag_purchase_clock_o",
 r:"procurement_frag_purchase_clock_r",
 procurement_source:"procurement_frag_purchase_clock_procurement_source",
 procurement_bill_source:"procurement_frag_purchase_clock_procurement_bill_source",
 procurement_promise_source:"procurement_frag_purchase_clock_procurement_promise_source",
};
async function purchaseClockFragment(alias:string){
 const kind=PURCHASE_CLOCK_FRAGMENTS[alias];
 if(!kind)throw new ApiError(503,"PROCUREMENT_NATIVE_READ_UNAVAILABLE","The native Procurement read service is unavailable.");
 return nativeProcurementFragment(kind);
}
export async function procurementSourcePredicate(database:SqlDatabase,actor:WorkContext|undefined,alias:string,purchased=true){
 return sourcePredicate(database,actor,alias,"commerce.read",purchased);
}
export async function supplierBillSourcePredicate(database:SqlDatabase,actor:WorkContext|undefined,alias:string,purchased=true){
 const scope=await sourcePredicate(database,actor,alias,"finance.read",purchased);
 if(await commercePackageEnforcementMode()==="disabled")return scope;
 return {...scope,where:`(${scope.where}) AND ${await supplierBillOwnerPredicate(alias)}`};
}
async function sourcePredicate(database:SqlDatabase,actor:WorkContext|undefined,alias:string,permission:"commerce.read"|"finance.read",purchased:boolean){
 const mode=await commercePackageEnforcementMode();
 if(mode==="disabled")return {where:"TRUE",args:[] as unknown[]};
 if(!actor||!hasPermission(actor,permission))return {where:"FALSE",args:[] as unknown[]};
 if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.purchasing"});
 const purchase=mode==="enforced"&&purchased?await purchaseClockFragment(alias):"TRUE";
 return {where:`${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?) AND ${assignmentReadSql(alias,permission)} AND ${purchase}`,args:[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]};
}
/** These predicates resolve actual RFQs and actual purchase orders before each
 * shared surface's LIMIT. A notification label cannot turn a Sales order into
 * a Supply source, or open another Company through an old projection. */
export async function procurementSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.purchasing"});
  return {where:"TRUE",args:[] as unknown[]};
 }
 const id=surface==="records"?"workspace_records.id":surface==="staff"?"staff_notifications.record_id":"e.source_id",company=surface==="records"?"workspace_records.company_id":surface==="staff"?"staff_notifications.company_id":"e.company_id";
 const [rfqHead,billHead]=await Promise.all([nativeProcurementFragment("procurement_frag_source_visible_rfq"),nativeProcurementFragment("procurement_frag_source_visible_bill")]);
 const rfq=await procurementSourcePredicate(database,actor,"procurement_source"),visible=`${rfqHead}${id} AND procurement_source.company_id=${company} AND ${rfq.where})`;
 const bill=await supplierBillSourcePredicate(database,actor,"procurement_bill_source"),billVisible=`${billHead}${id} AND procurement_bill_source.company_id=${company} AND ${bill.where})`;
 if(surface==="records"){const [actualRfqHead,actualBillHead]=await Promise.all([nativeProcurementFragment("procurement_frag_actual_source_rfq"),nativeProcurementFragment("procurement_frag_actual_source_bill")]);return {where:`(NOT(module_id='procurement' AND (EXISTS${actualRfqHead}${id}) OR EXISTS${actualBillHead}${id})) OR ${visible} OR ${billVisible})`,args:[...rfq.args,...bill.args]};}
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type",promise=await procurementSourcePredicate(database,actor,"procurement_promise_source"),promiseHead=await nativeProcurementFragment("procurement_frag_promise_source_visible");
 return {where:`(${type} NOT IN ('procurement_rfq','supplier_promise','supplier_bill') OR (${type}='procurement_rfq' AND ${visible}) OR (${type}='supplier_promise' AND ${promiseHead}${id} AND procurement_promise_source.company_id=${company} AND procurement_promise_source.kind='purchase' AND ${promise.where})) OR (${type}='supplier_bill' AND ${billVisible}))`,args:[...rfq.args,...promise.args,...bill.args]};
}

