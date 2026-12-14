import 'server-only';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeCrmReadAll,nativeCrmReadPlan} from './native-crm-read';
/** Family-18: the enforced source-scope and lead-projection texts are
 * owner-planned fragment kinds (`crm_rd_source_scope_*` /
 * `crm_rd_lead_projection_scope*` in native_read_sql.rs), byte-identical to
 * the retired TypeScript builders. This module selects the closed variant
 * for the surface/permission flags and binds the same positional args. */
const scopeArgs=(actor:WorkContext)=>[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.branchId,actor.userId,actor.branchId,actor.departmentId,actor.departmentId,actor.departmentId,actor.branchId,actor.assignmentId,actor.userId,actor.role,actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role];
export async function crmSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.crm']);return {where:'TRUE',args:[] as unknown[]};}
 const planned=await nativeCrmReadPlan(`crm_rd_source_scope_${surface}${hasPermission(actor,'commerce.read')?'':'_read_denied'}${hasPermission(actor,'pms.read')?'':'_pms_denied'}`,[]);
 return {where:planned.sql,args:scopeArgs(actor)};
}
/** Calendar and Sales customer readers retain their original scopes and apply
 * current CRM source/authority/purchase before grouping or limiting rows. */
export async function crmLeadProjectionScope(database:SqlDatabase,actor:WorkContext,_alias:'l'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.crm']);return {where:'TRUE',args:[] as unknown[]};}
 const planned=await nativeCrmReadPlan(`crm_rd_lead_projection_scope${hasPermission(actor,'commerce.read')?'':'_read_denied'}`,[]);
 return {where:planned.sql,args:[actor.assignmentId,actor.userId,actor.role]};
}
export async function filterCRMPurchasedWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 const selected=items.filter(item=>item.type==='crm_lead'||item.type==='crm_activity');if(!selected.length||await commercePackageEnforcementMode()!=='enforced')return items;
 const ids=[...new Set(selected.map(item=>item.id))],visible={args:scopeArgs(actor)},purchase=(await readPurchasedAccesses(database,'enforced',actor.companyId,['sales.crm']))['sales.crm'];
 const kind=hasPermission(actor,'commerce.sales')?(hasPermission(actor,'commerce.read')?(hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter':'crm_rd_analytics_work_filter_pms_denied'):hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_read_denied':'crm_rd_analytics_work_filter_read_denied_pms_denied'):hasPermission(actor,'commerce.read')?(hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_sales_denied':'crm_rd_analytics_work_filter_sales_denied_pms_denied'):hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_sales_denied_read_denied':'crm_rd_analytics_work_filter_sales_denied_read_denied_pms_denied';
 const rows=(await nativeCrmReadAll<{id:string;kind:string;can_act:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.userId,actor.companyId,ids.join(','),...visible.args],database)).results,map=new Map(rows.map(row=>[`${row.kind}:${row.id}`,row]));
 return items.flatMap(item=>{if(item.type!=='crm_lead'&&item.type!=='crm_activity')return [item];const row=map.get(`${item.type==='crm_lead'?'lead':'activity'}:${item.id}`);if(!row)return [];if(purchase.settleExisting&&row.can_act)return [item];return [{...item,canAct:false,actionKind:'work' as const,queue:item.queue==='completed'?'completed' as const:'waiting' as const,nextAction:'Review retained CRM source',flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value))}];});
}
