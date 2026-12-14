import {withAssetPurchasedRead,assetPurchaseControls} from "@erpx/assets-server/public/purchases";
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/commerce-server/public/commerce';
import type {Work,MaintenanceDowntimeEvidenceRow} from '@erpx/maintenance-server/domain/work';
import {createMaintenanceApplication,type MaintenanceRepository} from '@erpx/maintenance-server/application/work';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {availableServiceSpares} from '@erpx/inventory-server/public/inventory-consumption';
import {nativeMaintenanceOrgNodes} from './native-org-nodes';
import {executeNativeAll} from '@erpx/platform-runtime-server/public/native-plan';
import {maintenancePlan} from './finance-record-sources';
const args=(a:WorkContext)=>[a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];
function access(a:WorkContext,write=false){requirePermission(a,write?'records.write':'records.read');if(!hasModuleAccess(a.modules,'maintenance'))throw new ApiError(403,'MODULE_FORBIDDEN','Your current role cannot access maintenance.');}
function bindRepository(write:SqlDatabase,a:WorkContext,canReadParts=true):MaintenanceRepository {
 return {
  items:async()=>(await executeNativeAll<Work>(write,await maintenancePlan('maintenance_rd_work_items',[a.userId,...args(a)],'read',a))).results,
  assets:async()=>(await executeNativeAll<Row>(write,await maintenancePlan('maintenance_rd_work_assets',args(a),'read',a))).results,
  nodes:async()=>nativeMaintenanceOrgNodes(a),
  spares:branchId=>canReadParts?availableServiceSpares(write,a,branchId):Promise.resolve({stock:[],lots:[]}),
  consumptions:async id=>canReadParts?(await executeNativeAll<Row>(write,await maintenancePlan('maintenance_rd_work_consumptions',[id],'read',a))).results:[],
  history:async id=>(await executeNativeAll<Row>(write,await maintenancePlan('maintenance_rd_work_history',[id],'read',a))).results,
  async downtime(input){const values:unknown[]=[...args(a),input.to,input.from,input.query||null,input.cursor?.endedAt??null,input.cursor?.id??null,input.recordId||null,input.recordId?1:Math.max(1,Math.min(51,input.limit+1))];
 return (await executeNativeAll<MaintenanceDowntimeEvidenceRow>(write,await maintenancePlan('maintenance_rd_work_downtime',values,'read',a))).results;
 }
 };
}
function application(a:WorkContext,providedWrite?:SqlDatabase,canReadParts=true){return createMaintenanceApplication({actorId:a.userId,authorize:write=>access(a,write),canRead:()=>hasPermission(a,'records.read')&&hasModuleAccess(a.modules,'maintenance'),canWrite:()=>hasPermission(a,'records.write'),canReview:()=>hasPermission(a,'records.review'),clock:{now:()=>Date.now()},error:(status,code,message)=>new ApiError(status,code,message),repository:async()=>bindRepository(providedWrite??(await holdingResources(a.holdingId)).write,a,canReadParts)});}
export async function maintenanceWorkspace(a:WorkContext){return withAssetPurchasedRead(a,"assets.maintenance",async db=>({...await application(a,db).maintenanceWorkspace(),purchases:await assetPurchaseControls(a)}));}
export async function maintenanceDetail(a:WorkContext,id:string){return withAssetPurchasedRead(a,"assets.maintenance",async db=>{const purchases=await assetPurchaseControls(a);return {...await application(a,db,purchases?.["assets.parts-costs"]?.history!==false).maintenanceDetail(id),purchases};});}
export async function maintenanceDowntimeEvidenceRows(a:WorkContext,input:Parameters<ReturnType<typeof createMaintenanceApplication>['maintenanceDowntimeEvidenceRows']>[0],provided?:SqlDatabase){return withAssetPurchasedRead(a,"assets.downtime",db=>application(a,db).maintenanceDowntimeEvidenceRows(input),provided);}
export async function maintenanceWork(a:WorkContext){if(!hasPermission(a,"records.read")||!hasModuleAccess(a.modules,"maintenance"))return [];const purchase=(await assetPurchaseControls(a,["assets.maintenance"]))?.["assets.maintenance"];if(purchase&&!purchase.history)return [];const items=await withAssetPurchasedRead(a,"assets.maintenance",db=>application(a,db).maintenanceWork());return purchase&&!purchase.settleExisting?items.map(item=>({...item,canAct:false,queue:"waiting" as const})):items;}
