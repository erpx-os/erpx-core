import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {packageClockSql} from "@erpx/commercial-server/public/purchased-capability-sql";
import {nativeCommercialCapabilityPredicate}from "@erpx/commercial-server/adapters/native-owner-read";
import {commerceKindCapability,type CommercePurchaseActor} from "@erpx/commerce-server/adapters/purchase-boundary";
import {nativeCommerceReadAll} from './native-commerce-read';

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
 * Shared catalogue/party/warehouse references have no Sales/Supply gate here. */
export async function commerceSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"staff"|"inbox"|"records"){
 const mode=await commercePackageEnforcementMode();if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccesses(database,mode,actor.companyId,["sales.quotes","sales.orders","supply.purchasing"]);
  return {where:"TRUE",args:[] as unknown[]};
 }
 const id=surface==="staff"?"staff_notifications.record_id":surface==="inbox"?"e.source_id":"workspace_records.id";
 const company=surface==="staff"?"staff_notifications.company_id":surface==="inbox"?"e.company_id":"workspace_records.company_id";
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type";
 const actual=`o.id=${id} AND o.company_id=${company}`;
 const kinds=["quote","sales","purchase"] as const,fragments=await Promise.all(kinds.map(kind=>nativeCommercialCapabilityPredicate("o.company_id",commerceKindCapability(kind),"history","commerce_source_clock.now_ms")));const purchase=kinds.map((kind,index)=>`(o.kind='${kind}' AND ${fragments[index]})`).join(" OR ");
 const visible=`EXISTS(WITH commerce_source_clock AS MATERIALIZED (SELECT ${packageClockSql} now_ms) SELECT 1 FROM commerce_orders o CROSS JOIN commerce_source_clock WHERE ${actual} AND (${purchase}) AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND ${await assignmentReadSql("o","commerce.read")})`;
 const relevant=surface==="records"?`(module_id IN ('sales','procurement') AND EXISTS(SELECT 1 FROM commerce_orders o WHERE o.id=${id}))`:`${type}='commerce_order'`;
 if(!hasPermission(actor,"commerce.read"))return {where:`NOT (${relevant})`,args:[]};
 return {where:`(NOT (${relevant}) OR ${visible})`,args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]};
}

