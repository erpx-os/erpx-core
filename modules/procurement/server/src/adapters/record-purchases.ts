import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {supplierBillFragment} from "@erpx/procurement-server/adapters/bill-source-sql";
import {nativeProcurementFragment} from "./native-procurement-read";

/** Production source aliases registered in Rust; any other alias fails
 * closed like the native read bridge. */
const SRC=new Set(["o","r","procurement_source","procurement_bill_source","procurement_promise_source"]);
function binds(actor:WorkContext){return [actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role];}
async function srcFragment(alias:string,clock:boolean){
 if(!SRC.has(alias))throw new ApiError(503,"PROCUREMENT_NATIVE_READ_UNAVAILABLE","The native Procurement read service is unavailable.");
 return nativeProcurementFragment(`procurement_frag_src_${alias}_${clock?"clock":"true"}`);
}
export async function procurementSourcePredicate(database:SqlDatabase,actor:WorkContext|undefined,alias:string,purchased=true){
 const mode=await commercePackageEnforcementMode();
 if(mode==="disabled")return {where:"TRUE",args:[] as unknown[]};
 if(!actor||!hasPermission(actor,"commerce.read"))return {where:"FALSE",args:[] as unknown[]};
 if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.purchasing"});
 return {where:await srcFragment(alias,mode==="enforced"&&purchased),args:binds(actor)};
}
export async function supplierBillSourcePredicate(database:SqlDatabase,actor:WorkContext|undefined,alias:string,purchased=true){
 const mode=await commercePackageEnforcementMode();
 if(mode==="disabled")return {where:"TRUE",args:[] as unknown[]};
 if(!actor||!hasPermission(actor,"finance.read"))return {where:await supplierBillFragment(alias,"denied"),args:[] as unknown[]};
 if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.purchasing"});
 return {where:await supplierBillFragment(alias,mode==="enforced"&&purchased?"clock":"true"),args:binds(actor)};
}
/** These predicates resolve actual RFQs and actual purchase orders before each
 * shared surface's LIMIT. A notification label cannot turn a Sales order into
 * a Supply source, or open another Company through an old projection. The
 * whole enforced predicate plans in Rust per surface and permission pair;
 * disabled/shadow stay caller-side as before. */
export async function procurementSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();
 if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"supply.purchasing"});
  return {where:"TRUE",args:[] as unknown[]};
 }
 const commerce=hasPermission(actor,"commerce.read"),finance=hasPermission(actor,"finance.read");
 const variant=commerce&&finance?"both":commerce?"commerce":finance?"finance":"none";
 const args=[...(commerce?binds(actor):[]),...(surface!=="records"&&commerce?binds(actor):[]),...(finance?binds(actor):[])];
 return {where:await nativeProcurementFragment(`procurement_frag_scope_${surface}_${variant}`),args};
}
