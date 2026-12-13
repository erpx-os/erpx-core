import 'server-only';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {assignmentReadSql} from '@erpx/identity-access-server/public/record-source-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {crmPurchaseLeadRows,crmPurchaseActivityRows,crmPurchaseAccountRows,crmPurchaseContactRows,crmPurchaseGuestLinkRows,crmOpportunityExistsSql,crmOpportunityLeadSql,crmClockCteSql,crmAssignmentScopeExistsSql} from '@erpx/crm-server/adapters/purchases';
import {nativeCrmReadAll} from './native-crm-read';
import {crmProjectionFromSql,crmSelectBodySql} from './read-tail-r46-sql';
const crmNativeIdSql=(table:string)=>crmProjectionFromSql('id',table);
const nativeIds=[crmNativeIdSql('crm_leads'),crmNativeIdSql('crm_lead_activities'),crmNativeIdSql('crm_opportunities'),crmNativeIdSql('crm_accounts'),crmNativeIdSql('crm_contacts'),crmNativeIdSql('crm_guest_links')].join(' UNION ALL ');
const validLeads=crmSelectBodySql(`lead.* FROM (${crmPurchaseLeadRows}) lead WHERE NOT EXISTS(${crmOpportunityLeadSql}lead.id) OR EXISTS(${crmOpportunityExistsSql}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`);
/** Native record identity is classified independently of generic module labels.
 * Opportunity IDs are mapped to the original lead-ID command/read interface. */
const recordRows=crmSelectBodySql(`lead.id,'lead' kind,lead.id target_id,lead.company_id,lead.branch_id,lead.department_id,NULL::text created_by,NULL::text account_id,NULL::text contact_id FROM (${validLeads}) lead
 UNION ALL ${crmSelectBodySql(`activity.id,'activity',activity.id,activity.company_id,activity.branch_id,activity.department_id,NULL,NULL,NULL FROM (${crmPurchaseActivityRows}) activity JOIN (${validLeads}) lead ON lead.id=(${crmSelectBodySql('lead_id FROM crm_lead_activities WHERE id=activity.id')}) AND lead.company_id=activity.company_id`)}
 UNION ALL ${crmSelectBodySql(`opportunity.id,'lead',lead.id,lead.company_id,lead.branch_id,lead.department_id,NULL,NULL,NULL FROM crm_opportunities opportunity JOIN (${validLeads}) lead ON lead.id=opportunity.lead_id`)}
 UNION ALL ${crmSelectBodySql(`account.id,'account',account.id,account.company_id,NULL,NULL,account.created_by,account.id,NULL FROM (${crmPurchaseAccountRows}) account`)}
 UNION ALL ${crmSelectBodySql(`contact.id,'contact',contact.id,contact.company_id,NULL,NULL,contact.created_by,NULL,contact.id FROM (${crmPurchaseContactRows}) contact`)}
 UNION ALL ${crmSelectBodySql(`link.id,'guest-link',link.id,link.company_id,link.branch_id,NULL,link.created_by,NULL,native.contact_id FROM (${crmPurchaseGuestLinkRows}) link JOIN crm_guest_links native ON native.id=link.id`)}`);
function scope(actor:WorkContext,id:string,company:string){
 const history=purchasedCapabilityPredicate('crm_source.company_id','sales.crm','history','crm_clock.now_ms'),hotel=purchasedCapabilityPredicate('crm_source.company_id','pms.reservations','history','crm_clock.now_ms');
 return {where:`EXISTS(WITH crm_clock${crmClockCteSql} ${crmSelectBodySql(`1 FROM (${recordRows}) crm_source CROSS JOIN crm_clock WHERE crm_source.id=${id} AND crm_source.company_id=${company} AND ${hasPermission(actor,'commerce.read')?'TRUE':'FALSE'} AND ${history}
 AND CASE WHEN crm_source.kind IN ('lead','activity') THEN (?::text IS NULL OR crm_source.branch_id=?) AND (?::text IS NULL OR crm_source.department_id=?) ELSE (?::text IS NULL OR crm_source.created_by=? OR EXISTS(${crmSelectBodySql(`1 FROM (${validLeads}) scoped_lead JOIN crm_leads native ON native.id=scoped_lead.id WHERE scoped_lead.company_id=crm_source.company_id AND (native.account_id=crm_source.account_id OR native.contact_id=crm_source.contact_id) AND scoped_lead.branch_id=? AND (?::text IS NULL OR scoped_lead.department_id=?)`)})) END
 AND ${crmAssignmentScopeExistsSql('crm_source.company_id,COALESCE(crm_source.branch_id,?::text) branch_id,COALESCE(crm_source.department_id,?::text) department_id','crm_authority','commerce.read')}
 AND (crm_source.kind<>'guest-link' OR (${hasPermission(actor,'pms.read')?'TRUE':'FALSE'} AND (?::text IS NULL OR crm_source.branch_id=?) AND ${hotel} AND ${assignmentReadSql('crm_source','pms.read')})))`)}`,args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.branchId,actor.userId,actor.branchId,actor.departmentId,actor.departmentId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.branchId,actor.branchId,actor.assignmentId,actor.userId,actor.role]};
}
export async function crmSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.crm']);return {where:'TRUE',args:[] as unknown[]};}
 const id=surface==='records'?'workspace_records.id':surface==='staff'?'staff_notifications.record_id':'e.source_id',company=surface==='records'?'workspace_records.company_id':surface==='staff'?'staff_notifications.company_id':'e.company_id',type=surface==='staff'?'staff_notifications.record_type':'e.source_type',actual=`EXISTS(${crmSelectBodySql(`1 FROM (${nativeIds}) native_crm WHERE native_crm.id=${id}`)})`,relevant=surface==='records'?actual:`(${type} IN ('crm_lead','crm_activity','crm_account','crm_contact','crm_opportunity','crm_guest_link') OR ${actual})`,source=scope(actor,id,company);
 return {where:`(NOT ${relevant} OR ${source.where})`,args:source.args};
}
/** Calendar and Sales customer readers retain their original scopes and apply
 * current CRM source/authority/purchase before grouping or limiting rows. */
export async function crmLeadProjectionScope(database:SqlDatabase,actor:WorkContext,alias:'l'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.crm']);return {where:'TRUE',args:[] as unknown[]};}
 const history=purchasedCapabilityPredicate('crm_projection.company_id','sales.crm','history','crm_projection_clock.now_ms');
 return {where:`EXISTS(WITH crm_projection_clock${crmClockCteSql} ${crmSelectBodySql(`1 FROM (${validLeads}) crm_projection CROSS JOIN crm_projection_clock WHERE crm_projection.id=${alias}.id AND crm_projection.company_id=${alias}.company_id AND ${hasPermission(actor,'commerce.read')?'TRUE':'FALSE'} AND ${assignmentReadSql('crm_projection','commerce.read')} AND ${history})`)}`,args:[actor.assignmentId,actor.userId,actor.role]};
}
export async function filterCRMPurchasedWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 const selected=items.filter(item=>item.type==='crm_lead'||item.type==='crm_activity');if(!selected.length||await commercePackageEnforcementMode()!=='enforced')return items;
 const ids=[...new Set(selected.map(item=>item.id))],visible=scope(actor,'crm_work.id','crm_work.company_id'),purchase=(await readPurchasedAccesses(database,'enforced',actor.companyId,['sales.crm']))['sales.crm'];
 const kind=hasPermission(actor,'commerce.sales')?(hasPermission(actor,'commerce.read')?(hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter':'crm_rd_analytics_work_filter_pms_denied'):hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_read_denied':'crm_rd_analytics_work_filter_read_denied_pms_denied'):hasPermission(actor,'commerce.read')?(hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_sales_denied':'crm_rd_analytics_work_filter_sales_denied_pms_denied'):hasPermission(actor,'pms.read')?'crm_rd_analytics_work_filter_sales_denied_read_denied':'crm_rd_analytics_work_filter_sales_denied_read_denied_pms_denied';
 const rows=(await nativeCrmReadAll<{id:string;kind:string;can_act:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.userId,actor.userId,actor.companyId,ids.join(','),...visible.args],database)).results,map=new Map(rows.map(row=>[`${row.kind}:${row.id}`,row]));
 return items.flatMap(item=>{if(item.type!=='crm_lead'&&item.type!=='crm_activity')return [item];const row=map.get(`${item.type==='crm_lead'?'lead':'activity'}:${item.id}`);if(!row)return [];if(purchase.settleExisting&&row.can_act)return [item];return [{...item,canAct:false,actionKind:'work' as const,queue:item.queue==='completed'?'completed' as const:'waiting' as const,nextAction:'Review retained CRM source',flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value))}];});
}
