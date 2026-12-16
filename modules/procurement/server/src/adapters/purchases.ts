import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {commerceCompleteOwnerSourceReadLocks} from "@erpx/commerce-server/public/owner-source-locks";
import {nativeProcurementGuard,nativeProcurementLock,nativeProcurementReadFirst} from "./native-procurement-read";
import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {deferCommerceOwnerCheck} from "@erpx/commerce-server/public/purchase-boundary";
import {checkPurchasedCapability, readPurchasedAccess, companyPurchaseReadLocks, primePurchaseBoundary, purchaseCommandFailure, runPurchaseBoundary} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

type Target={kind:"rfq"|"purchase";id:string};
type Source={id:string;company_id:string;branch_id:string|null;department_id:string|null;image:string};
type Command={key:string;operation:string;purpose:CapabilityPurpose;permissions:readonly string[];target:Target;creating?:boolean};
const capability="supply.purchasing";
const sourceKind=(target:Target,lock:boolean)=>target.kind==="rfq"?(lock?'procurement_lock_source_rfq':'procurement_rd_source_rfq'):(lock?'procurement_lock_source_purchase':'procurement_rd_source_purchase');
const fenceKind=(target:Target)=>target.kind==="rfq"?'procurement_rd_source_fence_rfq':'procurement_rd_source_fence_purchase';
const scopeProbeKinds:Record<string,string>={"commerce.read":'procurement_rd_purchase_scope_commerce_read',"commerce.purchase":'procurement_rd_purchase_scope_commerce_purchase',"commerce.approve":'procurement_rd_purchase_scope_commerce_approve'};

async function source(database:SqlDatabase,actor:WorkContext,target:Target,lock=false):Promise<Source|null>{
 const kind=sourceKind(target,lock);
 const row=lock
  ? await (await nativeProcurementLock(kind,[target.id],database)).first<Source>()
  : await nativeProcurementReadFirst<Source>(kind,[target.id],database);
 if(!row||row.company_id!==actor.companyId||actor.branchId&&row.branch_id!==actor.branchId||actor.departmentId&&row.department_id!==actor.departmentId)return null;
 return row;
}
async function current(database:SqlDatabase,actor:WorkContext,permissions:readonly string[],record:Source|null,key:string){
 const scope=record??{company_id:actor.companyId,branch_id:actor.branchId,department_id:actor.departmentId};
 for(const permission of permissions){
  const kind=scopeProbeKinds[permission];if(!kind)throw new ApiError(403,"PROCUREMENT_ACCESS_CHANGED","Choose a current authorized purchasing work role.");
  const allowed=await nativeProcurementReadFirst<{allowed:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,scope.company_id,scope.branch_id,scope.department_id],database);
  if(!allowed?.allowed)throw new ApiError(403,"PROCUREMENT_ACCESS_CHANGED","Choose a current authorized purchasing work role.");
 }
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
function sourceFence(database:SqlDatabase,target:Target,record:Source,key:string){
 return [nativeProcurementGuard(database,key,"procurement-source",fenceKind(target),[record.id,record.image]),clearWorkflowCommandAssertions(database, key)];
}
function sourceFailure(error:unknown){
 const failure=error as {code?:string;detail?:string},detail=failure?.detail;
 if(failure?.code!=="23514"||!detail||!["procurement-source","rfq-handoff-source"].some(step=>detail.includes(step)))return null;
 const result=new ApiError(409,"PROCUREMENT_SOURCE_CHANGED","The purchasing source changed before commit. Refresh its workflow and retry.");result.cause=error;return result;
}
export async function procurementPurchaseAccess(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;
 await current(database,actor,["commerce.read"],null,`procurement-read:${randomUUID()}`);
 return readPurchasedAccess(database,mode,{companyId:actor.companyId,capability});
}
export async function requireProcurementPurchasedRead(database:SqlDatabase,actor:WorkContext){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose:"history"});
 return procurementPurchaseAccess(database,actor);
}

/** RFQ and promises retain their original receipts, independent review and
 * optimistic versions. All effects finish in this same Holding transaction. */
export async function withProcurementPurchasedCommand<Result>(actor:WorkContext,command:Command,run:(database:SqlDatabase)=>Promise<Result>){
 const owner=(await holdingResources(actor.holdingId)).write,mode=await commercePackageEnforcementMode();if(mode==="disabled")return run(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"TRANSACTION_REQUIRED","Purchasing requires its original Holding transaction.");
 try{return await owner.transaction(async database=>{
  const companyLocks=companyPurchaseReadLocks(database,actor.companyId);
  await database.batch([companyLocks[0],...(await commerceCompleteOwnerSourceReadLocks(database)),...companyLocks.slice(1)]);
  const receipt=await nativeProcurementReadFirst('procurement_rd_command_receipt_replay',[command.key,command.operation,actor.userId,actor.companyId],database);
  const scope={companyId:actor.companyId,capability,purpose:receipt?"history" as const:command.purpose};
  await checkPurchasedCapability(database,mode,scope);
  const before=await source(database,actor,command.target,true);
  if(!before&&!command.creating)throw new ApiError(404,"PROCUREMENT_SOURCE_NOT_FOUND","The original purchasing source was not found in this workspace.");
  const key=`procurement-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;
  await current(database,actor,command.permissions,before,key);await runPurchaseBoundary(database,boundary.before);
  const result=await run(database),after=await source(database,actor,command.target);
  if(!after)throw new ApiError(409,"PROCUREMENT_SOURCE_CHANGED","The original purchasing source changed.");
  await flushFinanceDeferredEffects(database);
  await current(database,actor,command.permissions,after,key);
  const observed=await runPurchaseBoundary(database,[...sourceFence(database,command.target,after,key),...boundary.after,clearWorkflowCommandAssertions(database, key)]);boundary.observe?.(observed);
  return result;
 });}catch(error){throw sourceFailure(error)??purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

/** Commerce owns the real PO. Register a source fence with that exact private
 * composition, so no RFQ check returns before the outer deferred effects. */
export async function prepareRfqPurchaseHandoff(database:SqlDatabase,actor:WorkContext,rfqId:string,orderId:string,key:string,editing:boolean){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return;
 await database.batch(companyPurchaseReadLocks(database,actor.companyId));
 const target:Target={kind:"rfq",id:rfqId},before=await source(database,actor,target,true);
 if(!before)throw new ApiError(404,"RFQ_NOT_FOUND","Quotation request not found in this scope.");
 const scope={companyId:actor.companyId,capability,purpose:"new-work" as const},boundaryKey=`rfq-handoff-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,boundaryKey,scope))!;
 await checkPurchasedCapability(database,mode,scope);await current(database,actor,["commerce.read","commerce.purchase"],before,boundaryKey);await runPurchaseBoundary(database,boundary.before);
 const sourceImage=JSON.parse(before.image) as {record:Record<string,unknown>;lines:unknown;offers:unknown;offerLines:unknown};
 const original=sourceImage.record;
 const expected:Record<string,unknown>={...original,...(editing?{}:{status:"ordered",order_id:orderId,version:Number(original.version)+1})};delete expected.updated_at;
 deferCommerceOwnerCheck(database,actor,async()=>{
  await current(database,actor,["commerce.read","commerce.purchase"],before,boundaryKey);
  try{const observed=await runPurchaseBoundary(database,[
   nativeProcurementGuard(database,boundaryKey,"rfq-handoff-source",'procurement_rd_rfq_handoff_source_guard',[rfqId,orderId,JSON.stringify({record:expected,lines:sourceImage.lines,offers:sourceImage.offers,offerLines:sourceImage.offerLines})]),
   ...boundary.after,clearWorkflowCommandAssertions(database, boundaryKey)
  ]);boundary.observe?.(observed);}catch(error){throw sourceFailure(error)??error;}
 });
}
