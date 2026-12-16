import "server-only";
import {randomUUID} from "node:crypto";
import type {FlowView} from "@erpx/platform-shared-ui/lib/flow";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {commerceKindCapability,commercePurchaseSource,requireCommerceCurrentAuthority,type CommercePurchaseActor} from "@erpx/commerce-server/adapters/purchase-boundary";
import {commerceWorkAccess} from "@erpx/commerce-server/adapters/record-purchases";
import {commerceCompleteOwnerSourceReadLocks} from "@erpx/commerce-server/adapters/owner-source-locks";
import {COMMERCE_LOCK_ORDER_STATE_SHARE,nativeCommerceLock} from "./native-commerce-lock";
import {nativeCommerceReadFirst} from "./native-commerce-read";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";

/** The generic Flow API supplies its original minimal actor and trusted Holding
 * pool. A product label or a transaction client cannot manufacture ownership. */
export async function requireCommerceFlowHistory(database:SqlDatabase,actor:CommercePurchaseActor,id:string){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return;
 const source=await commercePurchaseSource(database,actor,{type:"order",id});
 if(!source)throw new ApiError(404,"FLOW_NOT_FOUND","Workflow document not found in this workspace.");
 if(!hasPermission(actor,"commerce.read"))throw new ApiError(403,"COMMERCE_ACCESS_CHANGED","Choose a current authorized Commerce work role.");
 await requireCommerceCurrentAuthority(database,actor,["commerce.read"],source,`commerce-flow-read:${randomUUID()}`);
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:commerceKindCapability(source.kind),purpose:"history"});
}
export async function commerceDocumentFlow(database:SqlDatabase,actor:CommercePurchaseActor,view:FlowView){
 const access=await commerceWorkAccess(database,actor,[view.recordId]);
 if(access===null)return view;
 const source=access.get(view.recordId);
 if(!source?.history)throw new ApiError(403,"PACKAGE_REQUIRED","This Commerce document requires purchased access or retained history.");
 return source.canAct?view:{...view,canAct:false,canManage:false};
}

export async function withCommerceFlowAssignment<Result>(owner:SqlDatabase,actor:CommercePurchaseActor,id:string,
 command:{key:string;stepKey:string;saveDefault:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await commercePackageEnforcementMode();if(mode==="disabled")return run(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,"COMMERCE_TRANSACTION_REQUIRED","Commerce Flow requires its owned Holding transaction.");
 try{return await owner.transaction(async database=>{
  const locks=companyPurchaseReadLocks(database,actor.companyId);
  await database.batch([locks[0],...(await commerceCompleteOwnerSourceReadLocks(database)),...locks.slice(1)]);
  const order=await nativeCommerceLock(COMMERCE_LOCK_ORDER_STATE_SHARE,database,[actor.companyId,id]).first<{state:string;version:number}>();
  const before=await commercePurchaseSource(database,actor,{type:"order",id});
  if(!before)throw new ApiError(404,"FLOW_NOT_FOUND","Workflow document not found in this workspace.");
  if(!hasPermission(actor,"commerce.read"))throw new ApiError(403,"COMMERCE_ACCESS_CHANGED","Choose a current authorized Commerce work role.");
  const replay=await nativeCommerceReadFirst('commerce_rd_flow_assign_receipt',[command.key,id,actor.userId,actor.companyId],database);
  const newWork=command.saveDefault||["draft","submitted"].includes(order?.state??"")||before.kind==="quote"&&order?.state==="confirmed"
   ||["draft","submitted"].includes(command.stepKey)||before.kind==="quote"&&command.stepKey==="confirmed";
  const scope={companyId:actor.companyId,capability:commerceKindCapability(before.kind),purpose:replay?"history" as const:newWork?"new-work" as const:"settle-existing" as const};
  const key=`commerce-flow:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;
  await checkPurchasedCapability(database,mode,scope);
  await requireCommerceCurrentAuthority(database,actor,["commerce.read"],before,key);
  await runPurchaseBoundary(database,boundary.before);
  const result=await run(database);
  await flushFinanceDeferredEffects(database);
  const after=await commercePurchaseSource(database,actor,{type:"order",id});
  const current=await nativeCommerceReadFirst<{state:string;version:number}>('commerce_rd_order_state_version',[actor.companyId,id],database);
  if(!after||!current||order?.state!==current.state||order.version!==current.version||Object.keys(before).some(field=>before[field as keyof typeof before]!==after[field as keyof typeof after]))
   throw new ApiError(409,"COMMERCE_SOURCE_CHANGED","The original Commerce source or workspace changed. Review it again.");
  await requireCommerceCurrentAuthority(database,actor,["commerce.read"],after,key);
  const observations=await runPurchaseBoundary(database,[...boundary.after,clearWorkflowCommandAssertions(database, key)]);
  boundary.observe?.(observations);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
