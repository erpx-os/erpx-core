import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {commerceKindCapability,type CommercePurchaseActor} from "@erpx/commerce-server/adapters/purchase-boundary";
import {nativeCommerceReadAll,nativeCommerceReadPlan} from './native-commerce-read';

type Order={id:string;kind:"quote"|"sales"|"purchase";state:string};
/** Work's flow enrichment must not restore actions removed by a purchase or
 * current source decision. Draft/approval work needs active purchase; retained
 * fulfillment and cancellation remain available during draining. */
export async function commerceWorkAccess(database:SqlDatabase,actor:CommercePurchaseActor,ids:readonly string[]){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return null;
 if(!hasPermission(actor,"commerce.read"))return new Map<string,{history:boolean;canAct:boolean}>();
 const access=await readPurchasedAccesses(database,mode,actor.companyId,["sales.quotes","sales.orders","supply.purchasing"]);
 const rows=ids.length?await nativeCommerceReadAll<Order>('commerce_rd_work_order_access_any',[actor.companyId,ids.join(','),actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role],database):[];
 return new Map(rows.map(row=>{const allowed=access[commerceKindCapability(row.kind)],newWork=["draft","submitted"].includes(row.state)||row.kind==="quote"&&row.state==="confirmed";return [row.id,{history:allowed.history,canAct:newWork?allowed.newWork:allowed.settleExisting}];}));
}
/** Reference mode uses the same pre-enrichment owner gates as normal Work. */
export async function commerceWorkReferenceRows(database:SqlDatabase,actor:WorkContext){
 const rows=await nativeCommerceReadAll<Record<string,string|number|null>>('commerce_rd_work_reference_orders',[actor.companyId],database);
 const access=await commerceWorkAccess(database,actor,rows.map(row=>String(row.id)));
 return access===null?rows:rows.filter(row=>access.get(String(row.id))?.history);
}

/** The actual owner lookup is inside the predicate, before a consumer's LIMIT.
 * Shared catalogue/party/warehouse references have no Sales/Supply gate here.
 * Family-24: the enforced scope text is an owner-planned fragment kind
 * (`commerce_rd_source_scope_*` in `native_commerce_read_sql.rs`), byte-identical
 * to the retired TypeScript builders (clocked purchase EXISTS over the three
 * closed history predicates plus the identity assignment guard, per surface).
 * Only the closed variant is selected here; binds keep the retired order. */
export async function commerceSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccesses(database,mode,actor.companyId,["sales.quotes","sales.orders","supply.purchasing"]);
  return {where:"TRUE",args:[] as unknown[]};
 }
 const allowed=hasPermission(actor,"commerce.read");
 const planned=await nativeCommerceReadPlan(`commerce_rd_source_scope_${surface}${allowed?"":"_read_denied"}`,[]);
 return {where:planned.sql,args:allowed?[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]:[] as unknown[]};
}

