import 'server-only';
import {createHash} from 'node:crypto';
import type {CRMAnalyticsAccess} from '@erpx/crm-ui/lib/analytics-access';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-command-boundary';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeCrmReadFirst} from './native-crm-read';
export async function crmAnalyticsAccess(database:SqlDatabase,actor:WorkContext):Promise<CRMAnalyticsAccess|undefined>{
 const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;const capabilities=['sales.crm','sales.marketing','sales.orders','pms.reservations','pms.guest-accounts','finance.sales-posting','finance.hotel-posting','finance.accounting'],access=await readPurchasedAccesses(database,mode,actor.companyId,capabilities),current=async(permission:string,module?:string)=>{
  if(!hasPermission(actor,permission)||(module&&!actor.modules.includes(module)))return false;
  const kind=module==='marketing'&&permission==='records.read'?'crm_rd_analytics_current_records_marketing':permission==='commerce.read'?'crm_rd_analytics_current_commerce_read':permission==='pms.read'?'crm_rd_analytics_current_pms_read':permission==='finance.read'?'crm_rd_analytics_current_finance_read':undefined;
  if(!kind)throw new ApiError(503,'CRM_NATIVE_READ_UNAVAILABLE','The native CRM read service is unavailable.');
  const values=module?[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,module,actor.companyId,actor.branchId,actor.departmentId]:[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId];
  return !!(await nativeCrmReadFirst<{allowed:boolean}>(kind,values,database))?.allowed;
 };
 const [sales,marketing,hotel,finance]=await Promise.all([current('commerce.read'),current('records.read','marketing'),current('pms.read'),current('finance.read')]),crm=sales&&access['sales.crm'].history,marketingHistory=marketing&&access['sales.marketing'].history,hotelHistory=hotel&&access['pms.reservations'].history;
 return {crm,marketing:marketingHistory,hotel:hotelHistory,salesRevenue:crm&&access['sales.orders'].history&&access['finance.sales-posting'].history,hotelRevenue:crm&&hotelHistory&&access['pms.guest-accounts'].history&&access['finance.hotel-posting'].history,costs:marketingHistory&&finance&&access['finance.accounting'].history,revision:createHash('sha256').update(capabilities.map(id=>access[id].revision).join(':')).digest('hex')};
}
export function requireCRMReportAccess(access:CRMAnalyticsAccess|undefined,kind:'crm'|'marketing'|'options',raw?:{propertyId?:string;campaignId?:string;ownerId?:string}){
 if(!access)return;if(kind==='crm'&&!access.crm||kind==='marketing'&&!access.marketing||kind==='options'&&!access.crm&&!access.marketing)throw new ApiError(403,'REPORT_ACCESS_REQUIRED','The original current report authority and purchased history are required.');
 if(raw?.propertyId&&!access.hotel||raw?.campaignId&&!access.marketing||kind==='marketing'&&raw?.ownerId&&!access.crm)throw new ApiError(403,'REPORT_FILTER_UNAVAILABLE','That report filter is unavailable under current source access.');
}
