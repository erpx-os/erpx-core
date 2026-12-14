import 'server-only';
import contract from './marketing-select-head.json' with {type:'json'};
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {marketingClockedReportFrameSql} from './marketing-clocked-report-frame';
import {marketingPurchaseUnionSql} from './marketing-purchase-union-sql';
import {marketingPurchaseAssetRows,marketingPurchaseCandidateRows} from '@erpx/marketing-server/adapters/purchases';
import {marketingModuleMemberSql} from './module-membership';
import {marketingRecordScopeAuthoritySql} from './record-scope-authority';
import {marketingSourceIdsSql} from './marketing-source-id-sql';
import {nativeMarketingReadAll} from './native-marketing-read';
import {marketingSourceRowGuardSql} from './attachment-owner-version-guard';
const nativeIds=marketingSourceIdsSql();
const rows=marketingPurchaseUnionSql([
  ["asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id",`(${marketingPurchaseAssetRows}) asset`],
  ["candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id",`(${marketingPurchaseCandidateRows}) candidate`],
  ["id,'campaign',company_id,NULL,NULL",'marketing_campaigns'],
  ["cost.id,'campaign-cost',cost.company_id,NULL,NULL",'marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id'],
]);
/** Fam4: the EXISTS scope-where template lives in the native owner
 * contract beside the fam3 segments; this module fills the frame, id,
 * company, visible, history, authority and member slots only. The
 * clocked frame call, the source-row guard, the purchase-union rows,
 * the NOT wrapper and the non-enforced TRUE branch stay in place. */
const fill = (template: string, values: Record<string, string>): string =>
  template.replace(/\{([A-Za-z]+)\}/g, (_match, key: string) => values[key] ?? _match);
async function scope(actor:WorkContext,id:string,company:string){
 const history=await nativeCommercialCapabilityPredicate('marketing_source.company_id','sales.marketing','history','marketing_clock.now_ms');
 return {where:fill(contract.recordScopeWhere,{frame:marketingClockedReportFrameSql('marketing_clock','', '1', rows, 'marketing_source'),id,company,visible:hasPermission(actor,'records.read')&&actor.modules.includes('marketing')?'TRUE':'FALSE',history,authority:await marketingRecordScopeAuthoritySql('marketing_source','marketing_authority'),member:marketingModuleMemberSql('selected')}),args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId]};
}
export async function marketingSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await commercePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['sales.marketing']);return {where:'TRUE',args:[] as unknown[]};}
 const spec=contract.recordScopeSurfaces[surface],id=spec.id,company=spec.company,type=spec.type,actual=`${marketingSourceRowGuardSql('('+nativeIds+') native_marketing','native_marketing.id='+id)}`,relevant=surface==='records'?actual:`(${type} IN ('${contract.relevantSourceTypes.join("','")}') OR ${actual})`,source=await scope(actor,id,company);
 return {where:`(NOT ${relevant} OR ${source.where})`,args:source.args};
}
export async function filterMarketingPurchasedWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 const selected=items.filter(item=>item.type==='marketing_candidate');if(!selected.length||await commercePackageEnforcementMode()!=='enforced')return items;
 const ids=[...new Set(selected.map(item=>item.id))],access=await readPurchasedAccesses(database,'enforced',actor.companyId,['sales.crm','sales.marketing']);
 // Misc12 census: head permission (records.write+commerce.read+commerce.sales)
 // x visible scope (records.read+marketing module) collapse to four fixed
 // owner variants. The variable IN list rides the closed workIds channel as
 // a JSON text array (jsonb_array_elements_text); it is provably non-empty
 // here because the empty-selection guard above returned early and ids are
 // deduplicated, so the ANY rewrite binds exactly the retired IN semantics.
 const head=hasPermission(actor,'records.write')&&hasPermission(actor,'commerce.read')&&hasPermission(actor,'commerce.sales'),vis=hasPermission(actor,'records.read')&&actor.modules.includes('marketing');
 const kind=head?(vis?'marketing-work-filter-true-true':'marketing-work-filter-true-false'):(vis?'marketing-work-filter-false-true':'marketing-work-filter-false-false');
 const rows=(await nativeMarketingReadAll<{id:string;can_act:boolean}>(kind,{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,workIds:JSON.stringify(ids),branchId:actor.branchId,departmentId:actor.departmentId},database)).results,map=new Map(rows.map(row=>[row.id,row]));
 return items.flatMap(item=>{if(item.type!=='marketing_candidate')return [item];const row=map.get(item.id);if(!row)return [];if(row.can_act&&access['sales.crm'].settleExisting&&access['sales.marketing'].settleExisting)return [item];return [{...item,canAct:false,actionKind:'work' as const,queue:item.queue==='completed'?'completed' as const:'waiting' as const,nextAction:'Review retained Marketing source',flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value))}];});
}
