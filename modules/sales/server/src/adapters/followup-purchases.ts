import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {FollowupPurchaseControls} from '@erpx/sales-ui/lib/followup-purchases';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import {nativeSalesPlan,nativeSalesReadRows} from './native-sales-read';
type FollowupPurchaseTarget={kind:'followup'|'order';id:string};
type Source={id:string;company_id:string;branch_id:string;department_id:string|null;order_kind:'quote'|'sales';witness:string;owner_id:string|null;due_date:string|null;status:string|null;version:number|null};
const capability=(kind:Source['order_kind'])=>kind==='quote'?'sales.quotes':'sales.orders';
async function source(_database:SqlDatabase,actor:WorkContext,target:FollowupPurchaseTarget){
 /** Owner-local source read: the native owner executes both registered
  * statements (read-execute); only bounded target/scope identities cross
  * the wire. Callers open their own autocommit handle and write nothing
  * before this read, so pool execution observes the same committed state. */
 const values=[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];
 const row=(target.kind==='followup'
  ? await nativeSalesReadRows<Source>('sales_rd_followup_source_followup',values)
  : await nativeSalesReadRows<Source>('sales_rd_followup_source_order',values))[0]??null;
 if(!row)throw new ApiError(404,'CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND','The actual customer quotation or Sales source is unavailable in this workspace.');return row;
}
async function authority(_database:SqlDatabase,actor:WorkContext,permissions:readonly string[],record?:Source){
 for(const permission of permissions){if(!hasPermission(actor,permission))throw new ApiError(403,'FOLLOWUP_ACCESS_CHANGED','Choose a current authorized Sales role.');const current=(await nativeSalesReadRows<{allowed:boolean}>('sales_rd_followup_authority',[actor.assignmentId,actor.userId,actor.role,actor.companyId,record?.branch_id??actor.branchId,record?.department_id??actor.departmentId]))[0]??null;if(!current?.allowed)throw new ApiError(403,'FOLLOWUP_ACCESS_CHANGED','The original customer follow-up assignment is no longer current.');}
}
export async function followupPurchasedAccess(database:SqlDatabase,actor:WorkContext,target?:FollowupPurchaseTarget):Promise<FollowupPurchaseControls|undefined>{
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;const actual=target?await source(database,actor,target):undefined;await authority(database,actor,['commerce.read'],actual);const values=Object.values(await readPurchasedAccesses(database,mode,actor.companyId,actual?[capability(actual.order_kind)]:['sales.quotes','sales.orders']));return {newWork:values.some(value=>value.newWork),settleExisting:values.some(value=>value.settleExisting),history:values.some(value=>value.history),revision:values.map(value=>value.revision).join(':')};
}
export async function requireFollowupPurchasedRead(database:SqlDatabase,actor:WorkContext,target?:FollowupPurchaseTarget){const flags=await followupPurchasedAccess(database,actor,target);if(flags&&target&&!flags.history)throw new ApiError(403,'PACKAGE_REQUIRED','The actual quotation or Sales package history is required.');return flags;}
/** Enforced-mode projection binds for the native registry kinds (the fixed
 * source clause is inlined in Rust); non-enforced modes return no binds.
 * Ordinary CRM module access is not added. */
export async function followupProjectionScope(database:SqlDatabase,actor:WorkContext,_alias:'c'|'followup_projection'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.quotes','sales.orders']);return {args:[] as unknown[]};}
 return {args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]};
}
/** Owner-local source-read scope: the axum `command-plan` registry owns the
 * exact composed clause for each surface/permission variant, with the
 * followup_projection EXISTS inlined. Only the surface and commerce.read
 * selection cross the wire; the seven projection binds stay unchanged. */
export async function followupSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.quotes','sales.orders']);return {where:'TRUE',args:[] as unknown[]};}
 const read=hasPermission(actor,'commerce.read'),kind=surface==='records'?(read?'sales_rd_followup_source_scope_records_read':'sales_rd_followup_source_scope_records_deny'):surface==='staff'?(read?'sales_rd_followup_source_scope_staff_read':'sales_rd_followup_source_scope_staff_deny'):(read?'sales_rd_followup_source_scope_inbox_read':'sales_rd_followup_source_scope_inbox_deny'),projection=await followupProjectionScope(database,actor,'followup_projection');
 const where=(await nativeSalesPlan(kind,[])).sql;
 return {where,args:projection.args};
}
export async function filterFollowupPurchasedWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 const selected=items.filter(item=>item.type==='customer_followup');if(!selected.length||await commercePackageEnforcementMode()!=='enforced')return items;const ids=[...new Set(selected.map(item=>item.id))],projection=await followupProjectionScope(database,actor,'c'),access=await readPurchasedAccesses(database,'enforced',actor.companyId,['sales.quotes','sales.orders']);
 const sales=hasPermission(actor,'commerce.sales'),kind=hasPermission(actor,'commerce.read')?(sales?'sales_rd_followup_filter_purchase_read_sales':'sales_rd_followup_filter_purchase_read_nosales'):(sales?'sales_rd_followup_filter_purchase_deny_sales':'sales_rd_followup_filter_purchase_deny_nosales');
 // F1 chunked bind: one pool execute per batch of at most 500 ids, so
 // each read stays under the 500-row transport cap while the merged
 // map preserves the complete filtered set (absent ids stay absent).
 const rows:{id:string;order_kind:Source['order_kind'];can_act:boolean}[]=[];
 for(let i=0;i<ids.length;i+=500)rows.push(...await nativeSalesReadRows<{id:string;order_kind:Source['order_kind'];can_act:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.companyId,ids.slice(i,i+500).join(','),...projection.args]));
 const map=new Map(rows.map(row=>[row.id,row]));
 return items.flatMap(item=>{if(item.type!=='customer_followup')return [item];const row=map.get(item.id);if(!row)return [];if(row.can_act&&access[capability(row.order_kind)].settleExisting)return [item];return [{...item,canAct:false,actionKind:'work' as const,queue:item.queue==='completed'?'completed' as const:'waiting' as const,nextAction:'Review retained customer follow-up',flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value))}];});
}
