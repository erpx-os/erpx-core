import "server-only";
import {hasModuleAccess} from "@erpx/platform-catalogue/module-access";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {assetsPackageEnforcementMode,checkPurchasedCapability,readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {nativeAssetsPredicate,nativeAssetsReadFirst} from "./native-assets-read";

type AssetSourceKind="asset"|"maintenance_work"|"maintenance_plan";
const definitions={asset:{table:"operational_assets",module:"assets",capability:"assets.register",kind:"asset-source-exists",record:"asset-record-source-read"},maintenance_work:{table:"maintenance_work_orders",module:"maintenance",capability:"assets.maintenance",kind:"maintenance-work-source-exists",record:"maintenance-work-record-source-read"},maintenance_plan:{table:"maintenance_preventive_plans",module:"maintenance",capability:"assets.preventive",kind:"maintenance-plan-source-exists",record:"maintenance-plan-record-source-read"}} as const;
/** Closed alias set the owner registry plans embedded predicates for. The
 * purchased variants pair each alias with its source kind; the open variants
 * (shadow mode and unpurchased record reads) are alias-only because their
 * fragment carries no capability. Any other combination fails closed. */
const openPredicateKind=(alias:string)=>alias==="s"?"asset-source-predicate-s-open":alias==="asset_native_asset"?"asset-source-predicate-native-asset-open":alias==="asset_native_maintenance_work"?"asset-source-predicate-native-maintenance-work-open":alias==="asset_native_maintenance_plan"?"asset-source-predicate-native-maintenance-plan-open":alias==="asset_record_source"?"asset-source-predicate-record-open":null;
const purchasedPredicateKind=(alias:string,kind:AssetSourceKind)=>alias==="s"&&kind==="maintenance_work"?"asset-source-predicate-s-maintenance-work":alias==="s"&&kind==="maintenance_plan"?"asset-source-predicate-s-maintenance-plan":alias==="asset_native_asset"&&kind==="asset"?"asset-source-predicate-native-asset":alias==="asset_native_maintenance_work"&&kind==="maintenance_work"?"asset-source-predicate-native-maintenance-work":alias==="asset_native_maintenance_plan"&&kind==="maintenance_plan"?"asset-source-predicate-native-maintenance-plan":null;
const predicateScope=(actor:WorkContext)=>({companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role});
const sourceDenied=(actor:WorkContext,kind:AssetSourceKind)=>!hasPermission(actor,"records.read")||!hasModuleAccess(actor.modules,definitions[kind].module);
/** Fixed owner kinds select the actual source table. Project/Learning worker
 * references and generic records do not acquire an Assets purchase rule. The
 * owner registry plans the exact predicate fragment per closed alias; this
 * adapter composes no SQL and splices only the returned fragment and binds. */
export async function assetSourcePredicate(database:SqlDatabase,actor:WorkContext,alias:string,kind:AssetSourceKind,purchased=true){
 const mode=await assetsPackageEnforcementMode();if(mode==="disabled")return {where:"TRUE",args:[] as (string|number|null)[]};const definition=definitions[kind];
 if(sourceDenied(actor,kind))return {where:"FALSE",args:[] as (string|number|null)[]};
 if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:definition.capability});
 const plannedKind=mode==="enforced"&&purchased?purchasedPredicateKind(alias,kind):openPredicateKind(alias);
 if(!plannedKind)throw new ApiError(503,"ASSETS_READ_PLAN_INVALID","Review the Assets owner read plan.");
 const planned=await nativeAssetsPredicate(plannedKind,predicateScope(actor));
 return {where:planned.sql,args:[...planned.values] as (string|number|null)[]};
}
export async function assetSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await assetsPackageEnforcementMode();if(mode!=="enforced"){
  if(mode==="shadow")for(const capability of ["assets.register","assets.maintenance","assets.preventive"])await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability});
  return {where:"TRUE",args:[] as (string|number|null)[]};
 }
 const sources=await Promise.all((Object.entries(definitions) as [AssetSourceKind,(typeof definitions)[AssetSourceKind]][]).map(async([kind,definition])=>{
  const planned=await nativeAssetsPredicate(sourceDenied(actor,kind)?`asset-source-denied-${surface}-${kind}`:`asset-source-visible-${surface}-${kind}`,sourceDenied(actor,kind)?{}:predicateScope(actor));
  return {kind,definition,visible:planned.sql,args:[...planned.values] as (string|number|null)[]};
 }));
 if(surface==="records"){
  const actuals=await Promise.all((Object.keys(definitions) as AssetSourceKind[]).map(async kind=>(await nativeAssetsPredicate(`asset-source-actual-${kind}`,{})).sql));
  return {where:`(NOT(${(Object.values(definitions)).map((definition,index)=>`(module_id='${definition.module}' AND ${actuals[index]})`).join(" OR ")}) OR ${sources.map(source=>source.visible).join(" OR ")})`,args:sources.flatMap(source=>source.args)};
 }
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type";
 return {where:`(${type} NOT IN ('asset','maintenance_work','maintenance_plan') OR ${sources.map(source=>`(${type}='${source.kind}' AND ${source.visible})`).join(" OR ")})`,args:sources.flatMap(source=>source.args)};
}
export async function requireAssetWorkspaceRecordRead(database:SqlDatabase,actor:WorkContext,moduleId:string,id:string){
 const mode=await assetsPackageEnforcementMode();if(mode==="disabled"||!["assets","maintenance"].includes(moduleId))return;
 for(const [kind,definition] of Object.entries(definitions) as [AssetSourceKind,(typeof definitions)[AssetSourceKind]][]){
  if(definition.module!==moduleId||!await nativeAssetsReadFirst(definition.kind,{targetId:id},database))continue;
  const scope=await assetSourcePredicate(database,actor,"asset_record_source",kind,false);
  if(scope.where==="FALSE")throw new ApiError(404,"ASSETS_SOURCE_NOT_FOUND","The actual Assets or Maintenance source is unavailable in this workspace.");
  if(!await nativeAssetsReadFirst(definition.record,{targetId:id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role},database))throw new ApiError(404,"ASSETS_SOURCE_NOT_FOUND","The actual Assets or Maintenance source is unavailable in this workspace.");
  await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:definition.capability,purpose:"history"});
 }
}
