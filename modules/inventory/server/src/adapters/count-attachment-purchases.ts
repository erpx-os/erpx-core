import {serviceCountPersistedMarker,serviceInitialPhysicalStockCountSource,serviceInitialPhysicalStockCapabilities,serviceInitialPhysicalStockSourceLeases} from '@erpx/inventory-server/adapters/service-initial-physical-stock-count-source';
import {posInitialPhysicalStockCountMarked,posInitialPhysicalStockCountSource,posInitialPhysicalStockCapabilities,posInitialPhysicalStockSourceLeases} from '@erpx/inventory-server/adapters/pos-initial-physical-stock-count-source';
import {manufacturingInitialPhysicalStockCountMarked,manufacturingInitialPhysicalStockCountSource,manufacturingInitialPhysicalStockCapabilities,manufacturingInitialPhysicalStockSourceLeases} from '@erpx/inventory-server/adapters/manufacturing-initial-physical-stock-count-source';
import {initialPhysicalStockCountMarked,initialPhysicalStockCountSource,initialPhysicalStockCapabilities} from '@erpx/inventory-server/adapters/initial-physical-stock-count-source';
import "server-only";
import {serviceInitialCountExists} from './native-service-count-source';
import {countAttachmentImage,countAttachmentQualityImage} from './native-scoped-field';
import {nativeInventoryGuard,nativeInventoryLock} from './native-inventory-read';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {primePurchaseBoundary, observePurchaseResults, checkPurchasedCapability, readPurchasedAccesses, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import {financeDeferredEffectStatements} from "@erpx/finance-server/public/finance-transactions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {qualityPurchaseSourceReadLocks} from "@erpx/quality-server/public/purchase-sources";
import {requireCountPurchasedRead} from "@erpx/inventory-server/adapters/count-purchases";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

export type CountAttachmentPurchase={companyId:string;capability:string;additionalCapabilities:readonly string[];qualityWitness:string|null;initialWitness:string|null;manufacturingWitness:string|null;posWitness:string|null;serviceWitness:string|null;purpose:CapabilityPurpose;actor:WorkContext;targetId:string;witness:string};
const target=(type:string)=>type==="stock_count"||type==="inventory_stock_count";
export async function countAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string,purpose:CapabilityPurpose="settle-existing"):Promise<CountAttachmentPurchase|null>{
 if(!target(type))return null;
 const service=await serviceCountPersistedMarker(database,id),pos=await posInitialPhysicalStockCountMarked(database,id),manufacturing=await manufacturingInitialPhysicalStockCountMarked(database,id),initial=await initialPhysicalStockCountMarked(database,id);if(!initial&&!manufacturing&&!pos&&!service&&await commercePackageEnforcementMode()==='disabled')return null;
 const witness=await countAttachmentImage(database,id,actor.companyId);
 if(!witness)throw new ApiError(404,"ATTACHMENT_TARGET_NOT_FOUND","The original physical count source is unavailable.");
 if(service){const native=await serviceInitialCountExists(database,id,actor.companyId);const serviceWitness=await serviceInitialPhysicalStockCountSource(database,actor,id);if(!native||!serviceWitness)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original Service physical Count source is unavailable.');return {companyId:actor.companyId,capability:serviceInitialPhysicalStockCapabilities[0],additionalCapabilities:serviceInitialPhysicalStockCapabilities.slice(1),qualityWitness:null,initialWitness:null,manufacturingWitness:null,serviceWitness,posWitness:null,purpose,actor,targetId:id,witness};}
 if(pos){const posWitness=await posInitialPhysicalStockCountSource(database,actor,id);if(!posWitness)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original POS physical Count source is unavailable.');return {companyId:actor.companyId,capability:posInitialPhysicalStockCapabilities[0],additionalCapabilities:posInitialPhysicalStockCapabilities.slice(1),qualityWitness:null,initialWitness:null,manufacturingWitness:null,posWitness,serviceWitness:null,purpose,actor,targetId:id,witness};}
 if(manufacturing){const manufacturingWitness=await manufacturingInitialPhysicalStockCountSource(database,actor,id);if(!manufacturingWitness)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original Manufacturing physical Count source is unavailable.');return {companyId:actor.companyId,capability:manufacturingInitialPhysicalStockCapabilities[0],additionalCapabilities:manufacturingInitialPhysicalStockCapabilities.slice(1),qualityWitness:null,initialWitness:null,manufacturingWitness,posWitness:null,serviceWitness:null,purpose,actor,targetId:id,witness};}
 if(initial){const initialWitness=await initialPhysicalStockCountSource(database,actor,id);if(!initialWitness)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original Initial Physical Stock Count source is unavailable.');return {companyId:actor.companyId,capability:initialPhysicalStockCapabilities[0],additionalCapabilities:initialPhysicalStockCapabilities.slice(1),qualityWitness:null,initialWitness,manufacturingWitness:null,posWitness:null,serviceWitness:null,purpose,actor,targetId:id,witness};}
 const base=await readPurchasedAccesses(database,await commercePackageEnforcementMode(),actor.companyId,["supply.counts"]),qualityWitness=base["supply.counts"].codes[purpose]!=="GRANTED"?await countAttachmentQualityImage(database,id,actor.companyId):null;
 return {companyId:actor.companyId,capability:qualityWitness?"sales.orders":"supply.counts",additionalCapabilities:qualityWitness?["inventory.stock-core"]:[],qualityWitness,initialWitness:null,manufacturingWitness:null,posWitness:null,serviceWitness:null,purpose,actor,targetId:id,witness};
}
/** The original Files policy authorizes first, including review phase and Legal
 * holds. This owner gate covers purchase/current assignment and actual source. */
export async function authorizeCountAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){
 if(!target(type)||await commercePackageEnforcementMode()==='disabled'&&!await initialPhysicalStockCountMarked(database,id)&&!await manufacturingInitialPhysicalStockCountMarked(database,id)&&!await posInitialPhysicalStockCountMarked(database,id)&&!await serviceCountPersistedMarker(database,id))return;
 if(await serviceCountPersistedMarker(database,id))await countAttachmentPurchaseScope(database,actor,type,id,operation==='read'?'history':'settle-existing');
 await requireCountPurchasedRead(database,actor,id);
 const scope=await countAttachmentPurchaseScope(database,actor,type,id,operation==="read"?"history":"settle-existing");if(scope)for(const capability of [scope.capability,...scope.additionalCapabilities])await checkPurchasedCapability(database,scope.initialWitness||scope.manufacturingWitness||scope.posWitness||scope.serviceWitness?'enforced':await commercePackageEnforcementMode(),{companyId:actor.companyId,capability,purpose:scope.purpose});
}
export async function countAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly CountAttachmentPurchase[]){
 if(!scopes.length||await commercePackageEnforcementMode()==="disabled"&&!scopes.some(scope=>scope.initialWitness||scope.manufacturingWitness||scope.posWitness||scope.serviceWitness))return [];
 const locks=[...new Set(scopes.map(scope=>scope.companyId))].sort().map(id=>companyPurchaseReadLocks(database,id)),packageGrants=scopes.some(scope=>scope.serviceWitness||scope.posWitness||scope.manufacturingWitness)?await nativeInventoryLock('inventory_lock_company_package_grants',[],database):[];
 const service=scopes.some(scope=>scope.serviceWitness)?await serviceInitialPhysicalStockSourceLeases(database):[];
 const pos=scopes.some(scope=>scope.posWitness)?await posInitialPhysicalStockSourceLeases(database):[];
 const manufacturing=scopes.some(scope=>scope.manufacturingWitness)?await manufacturingInitialPhysicalStockSourceLeases(database):[];
 return [...(scopes.some(scope=>scope.serviceWitness)?[...packageGrants,...service]:[]),...(scopes.some(scope=>scope.posWitness)?[...packageGrants,...pos]:[]),...(scopes.some(scope=>scope.manufacturingWitness)?[...packageGrants,...manufacturing]:[]),...locks.map(items=>items[0]),...await qualityPurchaseSourceReadLocks(database),...locks.flatMap(items=>items.slice(1))];
}
export async function countAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly CountAttachmentPurchase[]){
 const mode=await commercePackageEnforcementMode();if(!scopes.length||mode==="disabled"&&!scopes.some(scope=>scope.initialWitness||scope.manufacturingWitness||scope.posWitness||scope.serviceWitness))return undefined;
 const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetId}:${scope.purpose}`,scope])).values()];
 const boundaries=await Promise.all(unique.flatMap(scope=>[scope.capability,...scope.additionalCapabilities].map(async capability=>{const key=`count-file:${randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,(scope.initialWitness||scope.manufacturingWitness||scope.posWitness||scope.serviceWitness)?"enforced":mode,key,{...scope,capability}))!};})));
 const guards=async(phase:string)=>{
  const statements:SqlStatement[]=[];
  for(const scope of unique){
   const key=`count-file-${phase}:${randomUUID()}`,actor=scope.actor;
   statements.push(
    ...(await nativeInventoryLock('inventory_lock_count_attachment_count',[scope.targetId,scope.companyId],database)),
    ...(await nativeInventoryLock('inventory_lock_assignment_row',[actor.assignmentId,actor.companyId],database)),
    ...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),
    ...(scope.initialWitness?[nativeInventoryGuard(process.env.NODE_ENV === 'production' ? 'inventory_guard_count_file_initial_source_prod' : 'inventory_guard_count_file_initial_source_dev',key,'count-file-initial-source',[scope.targetId,scope.companyId,scope.initialWitness])]:[]),
    ...(scope.serviceWitness?[nativeInventoryGuard(process.env.NODE_ENV === 'production' ? 'inventory_guard_count_file_service_source_prod' : 'inventory_guard_count_file_service_source_dev',key,'count-file-service-source',[scope.targetId,scope.companyId,scope.serviceWitness])]:[]),
    ...(scope.posWitness?[nativeInventoryGuard(process.env.NODE_ENV === 'production' ? 'inventory_guard_count_file_pos_source_prod' : 'inventory_guard_count_file_pos_source_dev',key,'count-file-pos-source',[scope.targetId,scope.companyId,scope.posWitness])]:[]),
    ...(scope.manufacturingWitness?[nativeInventoryGuard(process.env.NODE_ENV === 'production' ? 'inventory_guard_count_file_manufacturing_source_prod' : 'inventory_guard_count_file_manufacturing_source_dev',key,'count-file-manufacturing-source',[scope.targetId,scope.companyId,scope.manufacturingWitness])]:[]),
    ...(scope.qualityWitness?[nativeInventoryGuard('inventory_guard_count_file_quality_source',key,"count-file-quality-source",[scope.targetId,scope.companyId,scope.qualityWitness])]:[]),
    nativeInventoryGuard('inventory_guard_count_file_owner',key,"count-file-owner",[scope.targetId,scope.companyId,scope.witness]),
    nativeInventoryGuard('inventory_guard_count_authority',key,"count-file-authority",[scope.targetId,scope.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.userId,actor.role]),
    clearWorkflowCommandAssertions(database, key),
   );
  }
  return statements;
 };
 const before=await guards("before"),after=await guards("after");
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...before],after:[...financeDeferredEffectStatements(database),...after,...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database, item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
export function countAttachmentFailure(error:unknown){
 let current=error;
 for(let depth=0;depth<5&&current&&typeof current==="object";depth++){
  const failure=current as {code?:string;detail?:string;cause?:unknown};
  if(failure.code==="23514"&&failure.detail?.includes("count-file-"))return new ApiError(409,"COUNT_ATTACHMENT_CHANGED","The physical count source or current file authority changed. Refresh before retrying.");
  current=failure.cause;
 }
 return null;
}
