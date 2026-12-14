import {withAssetPurchasedRead,assetPurchaseControls} from "@erpx/assets-server/public/purchases";
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {Row} from '@erpx/commerce-server/public/commerce';
import type {WorkItem} from "@erpx/work-projection-ui/lib/work-item";
import type {Clock} from "@erpx/platform-shared-server/application/ports";
export type Work=Row&{id:string;version:number;status:string;owner_id:string;created_by:string;updated_at:number;owner_eligible:number;can_review:number;scheduled_at:number|null;blocked_reason:string|null;asset_code:string;asset_name:string;title:string;priority:string};
export type MaintenanceDowntimeEvidenceRow={id:string;version:string;status:string;title:string;asset_code:string;asset_name:string;downtime_started_at:string;downtime_ended_at:string};
type DowntimeQuery={from:number;to:number;query:string;limit:number;cursor?:{endedAt:number;id:string};recordId?:string};
export type MaintenanceRepository={
 items():Promise<Work[]>;assets():Promise<Row[]>;nodes?():Promise<Row[]>;
 spares(branchId:string):Promise<Awaited<ReturnType<typeof import("@erpx/inventory-server/public/inventory-consumption").availableServiceSpares>>>;
 consumptions(id:string):Promise<Row[]>;history(id:string):Promise<Row[]>;
 downtime(input:DowntimeQuery):Promise<MaintenanceDowntimeEvidenceRow[]>;
};
/** Retained Maintenance reads. Work creation and transitions are native
 * (`erpx-server-maintenance`); this port only shapes the owner rows the
 * workspace, Work projection and downtime evidence still consume. */
export function createMaintenanceApplication(ports:{
 actorId:string;authorize(write?:boolean):void;canRead():boolean;canWrite():boolean;canReview():boolean;
 clock:Clock;repository():Promise<MaintenanceRepository>;error(status:number,code:string,message:string):Error;
}) {
 const fail=(status:number,code:string,message:string):never=>{throw ports.error(status,code,message);};
 async function maintenanceWorkspace() {
  ports.authorize();const repository=await ports.repository();
  return {items:await repository.items(),assets:await repository.assets(),nodes:await repository.nodes?.()??[],canCreate:ports.canWrite()};
 }
 async function maintenanceDetail(id:string) {
  const data=await maintenanceWorkspace(),work=data.items.find(item=>item.id===id);
  if(!work) return fail(404,"MAINTENANCE_WORK_NOT_FOUND","Maintenance work order not found in this scope.");
  const repository=await ports.repository();
  return {...data,work,spares:await repository.spares(String(work.branch_id)),consumptions:await repository.consumptions(id),history:await repository.history(id)};
 }
 async function maintenanceDowntimeEvidenceRows(input:DowntimeQuery) {ports.authorize();return (await ports.repository()).downtime(input);}
 async function maintenanceWork():Promise<WorkItem[]> {
  if(!ports.canRead()) return [];
  const {items}=await maintenanceWorkspace();
  return items.map(work=>{
   const terminal=["completed","cancelled"].includes(work.status),manage=ports.canReview()&&Number(work.can_review)>0,own=work.owner_id===ports.actorId&&Number(work.owner_eligible)>0,canAct=!terminal&&(own||manage);
   return {id:String(work.id),type:"maintenance_work",title:`${work.asset_code} · ${work.title}`,detail:`${work.asset_name} · ${work.priority} priority`,href:`/maintenance/${work.id}`,status:String(work.status),updatedAt:Number(work.updated_at),dueAt:work.scheduled_at?Number(work.scheduled_at):null,queue:terminal?"completed":canAct?"todo":"waiting",canAct,responsibleQueue:"Assigned maintenance owner",nextAction:work.status==="blocked"?"Resolve blocker and resume":work.status==="in_progress"?"Record completion evidence":"Schedule or start work",blocker:Number(work.owner_eligible)?work.blocked_reason:"Assigned maintenance owner is no longer eligible; reviewer reassignment is required",relationships:[work.owner_id===ports.actorId?"assigned":work.created_by===ports.actorId?"requested":manage?"team":"team"]};
  });
 }
 return {maintenanceWorkspace,maintenanceDetail,maintenanceDowntimeEvidenceRows,maintenanceWork};
}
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
