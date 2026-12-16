import {marketingAnalyticsSource} from '@erpx/marketing-server/public/analytics-sources';
import 'server-only';
import type {CRMAnalyticsAccess} from '@erpx/crm-ui/lib/analytics-access';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createCRMAnalyticsApplication,type CRMAnalyticsRepository,type CRMAnalyticsRow as Row} from '@erpx/crm-server/application/analytics';
import {n,s,analyticsRange,analyticsSchema} from '@erpx/crm-server/domain/analytics';
import {crmLeadProjectionScope} from '@erpx/crm-server/adapters/record-purchases';
import {crmAnalyticsAccess,requireCRMReportAccess} from '@erpx/crm-server/adapters/analytics-purchases';
import {nativeCrmReadAll} from './native-crm-read';
export type {AnalyticsFilters} from '@erpx/crm-server/domain/analytics';
// Only the bind args are consumed: the native analytics kinds encode the
// hotel/sales purchase+assignment scope in Rust and select by args length.
function hotelHistory(actor:WorkContext,access:CRMAnalyticsAccess|undefined,privateHistory:boolean){
 if(!access)return {args:[] as unknown[]};if(!access.hotel||!privateHistory&&!access.hotelRevenue)return {args:[] as unknown[]};
 return {args:[actor.assignmentId,actor.userId,actor.role]};
}
function salesHistory(actor:WorkContext,access:CRMAnalyticsAccess|undefined,revenue=false){
 if(!access)return {args:[] as unknown[]};if(!access.crm||revenue&&!access.salesRevenue)return {args:[] as unknown[]};
 return {args:[actor.assignmentId,actor.userId,actor.role]};
}
function application(a:WorkContext,access?:CRMAnalyticsAccess){
 let resource:Promise<Awaited<ReturnType<typeof holdingResources>>['write']>|null=null;const database=()=>resource??=holdingResources(a.holdingId).then(x=>x.write);
 const repository:CRMAnalyticsRepository={
  async options(){const write=await database(),crm=await crmLeadProjectionScope(write,a),marketing=await marketingAnalyticsSource(write,a,'campaign');
   const [branches,properties,campaigns,owners]=await Promise.all([
    nativeCrmReadAll<Row>('crm_rd_analytics_branch_options',[a.companyId,a.branchId,a.branchId],write),
    access&&!access.hotel?Promise.resolve({results:[] as Row[]}):nativeCrmReadAll<Row>(access?'crm_rd_analytics_property_options_scoped':'crm_rd_analytics_property_options',[a.companyId,a.branchId,a.branchId,...(access?[a.departmentId,a.assignmentId,a.userId,a.role]:[])],write),
    access&&!access.marketing?Promise.resolve({results:[] as Row[]}):nativeCrmReadAll<Row>(marketing.args.length===0?'crm_rd_analytics_campaign_options':'crm_rd_analytics_campaign_options_enforced',[...marketing.args,a.companyId],write),
    access&&!access.crm?Promise.resolve({results:[] as Row[]}):nativeCrmReadAll<Row>(crm.args.length===0?'crm_rd_analytics_owner_options':'crm_rd_analytics_owner_options_scoped',[a.companyId,a.branchId,a.branchId,...crm.args],write)
   ]);return {branches:branches.results,properties:properties.results,campaigns:campaigns.results,owners:owners.results};
  },
  async baseRows(f){if(access&&!access.crm)return [];const write=await database(),crm=await crmLeadProjectionScope(write,a),hotel=hotelHistory(a,access,true),sales=salesHistory(a,access),touch=await marketingAnalyticsSource(write,a,'touch');
   return (await nativeCrmReadAll<Row>(!access?'crm_rd_analytics_base_rows':crm.args.length===0?(hotel.args.length?'crm_rd_analytics_base_rows_shadow':'crm_rd_analytics_base_rows_shadow_hotel_denied'):hasPermission(a,'pms.read')?(hasPermission(a,'records.read')&&a.modules.includes('marketing')?(hotel.args.length?'crm_rd_analytics_base_rows_scoped':'crm_rd_analytics_base_rows_scoped_hotel_denied'):hotel.args.length?'crm_rd_analytics_base_rows_scoped_records_denied':'crm_rd_analytics_base_rows_scoped_records_denied_hotel_denied'):hasPermission(a,'records.read')&&a.modules.includes('marketing')?'crm_rd_analytics_base_rows_scoped_pms_denied':'crm_rd_analytics_base_rows_scoped_records_denied_pms_denied',[...sales.args,...hotel.args,a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,f.branchId??null,f.branchId??null,f.ownerId??null,f.ownerId??null,f.propertyId??null,f.propertyId??null,f.campaignId??null,...touch.args,f.campaignId??null,...crm.args],write)).results;
  },
  async revenue(f){if(access&&!access.crm)return new Map();const write=await database(),crm=await crmLeadProjectionScope(write,a),sales=salesHistory(a,access,true),hotel=hotelHistory(a,access,false);
   const rows=(await nativeCrmReadAll<Row>(!access?'crm_rd_analytics_revenue':crm.args.length===0?(hotel.args.length?'crm_rd_analytics_revenue_shadow':'crm_rd_analytics_revenue_shadow_hotel_denied'):sales.args.length?(hotel.args.length?'crm_rd_analytics_revenue_scoped':'crm_rd_analytics_revenue_scoped_hotel_denied'):hotel.args.length?'crm_rd_analytics_revenue_scoped_sales_denied':'crm_rd_analytics_revenue_scoped_sales_denied_hotel_denied',[a.companyId,f.from,f.to,...sales.args,...crm.args,a.companyId,f.from,f.to,...hotel.args,...crm.args],write)).results;return new Map(rows.map(row=>[s(row.lead_id),n(row.amount)]));
  },
  async events(_f,end){if(access&&!access.crm)return [];const write=await database(),crm=await crmLeadProjectionScope(write,a);return (await nativeCrmReadAll<Row>(crm.args.length===0?'crm_rd_analytics_events':'crm_rd_analytics_events_scoped',[a.companyId,end,a.branchId,a.branchId,a.departmentId,a.departmentId,...crm.args],write)).results;},
  async overdue(f,today){if(access&&!access.crm)return [];const write=await database(),crm=await crmLeadProjectionScope(write,a);return (await nativeCrmReadAll<Row>(crm.args.length===0?'crm_rd_analytics_overdue':'crm_rd_analytics_overdue_scoped',[a.companyId,today,a.branchId,a.branchId,f.ownerId??null,f.ownerId??null,...crm.args],write)).results;},
  async candidates(f,start,end){if(access&&!access.marketing)return [];const write=await database(),marketing=await marketingAnalyticsSource(write,a,'candidate');return (await nativeCrmReadAll<Row>(marketing.args.length===0?'crm_rd_analytics_candidates':'crm_rd_analytics_candidates_enforced',[...marketing.args,a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId,f.branchId??null,f.branchId??null,start,end],write)).results;},
  async touches(){if(access&&(!access.marketing||!access.crm))return [];const write=await database(),crm=await crmLeadProjectionScope(write,a),marketing=await marketingAnalyticsSource(write,a,'touch');return (await nativeCrmReadAll<Row>(marketing.args.length===0?'crm_rd_analytics_touches':hasPermission(a,'pms.read')?'crm_rd_analytics_touches_enforced':'crm_rd_analytics_touches_enforced_pms_denied',[...marketing.args,a.companyId,...crm.args],write)).results;},
  async qualificationEvents(_f,end){if(access&&!access.crm)return [];const write=await database(),crm=await crmLeadProjectionScope(write,a);return (await nativeCrmReadAll<Row>(crm.args.length===0?'crm_rd_analytics_qualification_events':'crm_rd_analytics_qualification_events_scoped',[a.companyId,end,...crm.args],write)).results;},
  async costs(f){if(access&&!access.costs)return [];const write=await database(),marketing=await marketingAnalyticsSource(write,a,'cost');return (await nativeCrmReadAll<Row>(!access?'crm_rd_analytics_costs':marketing.args.length===0?'crm_rd_analytics_costs_shadow':'crm_rd_analytics_costs_enforced',[...marketing.args,a.companyId,f.from,f.to,...(access?[a.branchId,a.departmentId,a.assignmentId,a.userId,a.role]:[])],write)).results;}
 };
 return createCRMAnalyticsApplication({actor:a,access,clock:{now:()=>Date.now()},repository,authorize(kind){requirePermission(a,kind==='crm'?'commerce.read':'records.read');if(kind==='marketing'&&!hasModuleAccess(a.modules,'marketing'))throw new ApiError(403,'MODULE_FORBIDDEN','Marketing access required.');}});
}
async function translated<Result>(action:()=>Promise<Result>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
export function defaultAnalyticsRange(){return analyticsRange(Date.now());}
export function analyticsOptions(a:WorkContext){return translated(async()=>{const access=await crmAnalyticsAccess((await holdingResources(a.holdingId)).write,a);requireCRMReportAccess(access,'options');const view=await application(a,access).analyticsOptions();return {...view,...(access?{access}: {})};});}
export function crmAnalytics(a:WorkContext,raw:unknown){return translated(async()=>{const access=await crmAnalyticsAccess((await holdingResources(a.holdingId)).write,a);requireCRMReportAccess(access,'crm');const filters=analyticsSchema.parse(raw);requireCRMReportAccess(access,'crm',filters);const report=await application(a,access).crmAnalytics(filters);return {...report,...(access?{access}: {})};});}
export function marketingAnalytics(a:WorkContext,raw:unknown){return translated(async()=>{const access=await crmAnalyticsAccess((await holdingResources(a.holdingId)).write,a);requireCRMReportAccess(access,'marketing');const filters=analyticsSchema.parse(raw);requireCRMReportAccess(access,'marketing',filters);const report=await application(a,access).marketingAnalytics(filters);return {...report,...(access?{access}: {})};});}
