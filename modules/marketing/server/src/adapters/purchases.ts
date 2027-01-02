import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {workContextGuards,financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {readPurchasedAccesses, checkPurchasedCapability, companyPurchaseReadLocks, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure} from "@erpx/commercial-server/public/purchase-boundary-client";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {flushFinanceDeferredEffects} from "@erpx/finance-server/public/finance-transactions";
import {marketingExpenseSourceReadLocks} from "@erpx/finance-server/public/marketing-expenses";
import {isTransactionalSqlDatabase,type SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {crmMarketingSourceReadLocks} from "@erpx/marketing-server/adapters/crm-purchase-sources";
import {marketingPurchaseRowsSql} from "./marketing-purchase-rows-sql";
import {nativeMarketingLock,nativeMarketingReadFirst} from "./native-marketing-read";
type MarketingPurchaseControls={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};
export type MarketingPurchaseTarget={kind:"asset"|"candidate"|"campaign"|"campaign-cost";id:string};
export const marketingPurchaseAssetRows=marketingPurchaseRowsSql('asset');
export const marketingPurchaseCandidateRows=marketingPurchaseRowsSql('candidate');
const sourceKinds:Record<MarketingPurchaseTarget['kind'],string>={asset:'marketing-purchase-source-asset',candidate:'marketing-purchase-source-candidate',campaign:'marketing-purchase-source-campaign',"campaign-cost":'marketing-purchase-source-campaign-cost'};
const scopeKinds:Record<string,string>={"records.read":'marketing-scope-records-read',"records.write":'marketing-scope-records-write',"finance.read":'marketing-scope-finance-read'};
const handoffKinds:Record<string,string>={"commerce.read":'marketing-scope-handoff-commerce-read',"commerce.sales":'marketing-scope-handoff-commerce-sales'};
type Source={id:string;company_id:string;branch_id:string|null;department_id:string|null;witness:string};
export async function marketingPurchaseSourceReadLocks(database:SqlDatabase){return [...marketingExpenseSourceReadLocks(database),...await crmMarketingSourceReadLocks(database),await nativeMarketingLock('marketing-lock-purchase',{},database)];}
async function assignmentAllowed(database:SqlDatabase,actor:WorkContext,kind:string|undefined){if(!kind)throw new ApiError(403,'MARKETING_ACCESS_CHANGED','The original Marketing assignment is no longer current.');const row=await nativeMarketingReadFirst<{allowed:boolean}>(kind,{assignmentId:actor.assignmentId,userId:actor.userId,role:actor.role,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId},database);return !!row?.allowed;}
async function source(database:SqlDatabase,actor:WorkContext,target:MarketingPurchaseTarget){const result=await nativeMarketingReadFirst<Source>(sourceKinds[target.kind],{recordId:target.id,companyId:actor.companyId,branchId:actor.branchId,departmentId:actor.departmentId,userId:actor.userId,assignmentId:actor.assignmentId,permissions:actor.iam?.permissions},database);if(!result)throw new ApiError(404,"MARKETING_SOURCE_NOT_FOUND","The original Marketing source is unavailable in this workspace.");return result;}
export async function requireMarketingCurrentAuthority(database:SqlDatabase,actor:WorkContext,permissions:readonly string[],key:string){
 if(!actor.modules.includes('marketing'))throw new ApiError(403,'MODULE_FORBIDDEN','Your current role cannot access Marketing.');
 for(const permission of new Set(permissions)){
  if(!hasPermission(actor,permission))throw new ApiError(403,'MARKETING_ACCESS_CHANGED','Choose a current Marketing work role.');
  if(!await assignmentAllowed(database,actor,scopeKinds[permission]))throw new ApiError(403,'MARKETING_ACCESS_CHANGED','The original Marketing assignment is no longer current.');
 }
 const selected=await nativeMarketingReadFirst<{allowed:boolean}>('marketing-module-member-allowed',{assignmentId:actor.assignmentId},database);if(!selected?.allowed)throw new ApiError(403,'MARKETING_ACCESS_CHANGED','The original Marketing module is no longer selected.');
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
export async function marketingSourceAccess(database:SqlDatabase,actor:WorkContext,target?:MarketingPurchaseTarget):Promise<MarketingPurchaseControls|undefined>{const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;await requireMarketingCurrentAuthority(database,actor,['records.read'],`marketing-read:${randomUUID()}`);if(target)await source(database,actor,target);const access=(await readPurchasedAccesses(database,mode,actor.companyId,['sales.marketing']))['sales.marketing'];return {newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision};}
export async function requireMarketingPurchasedRead(database:SqlDatabase,actor:WorkContext,target?:MarketingPurchaseTarget){const access=await marketingSourceAccess(database,actor,target);if(access&&!access.history)throw new ApiError(403,'PACKAGE_REQUIRED','The Marketing addon or retained history is required.');return access;}
export async function marketingFinanceHistory(database:SqlDatabase,actor:WorkContext){const mode=await commercePackageEnforcementMode();if(mode==='disabled')return true;if(!hasPermission(actor,'finance.read'))return false;await requireMarketingCurrentAuthority(database,actor,['records.read','finance.read'],`marketing-finance-read:${randomUUID()}`);return (await readPurchasedAccesses(database,mode,actor.companyId,['finance.accounting']))['finance.accounting'].history;}
export async function marketingHandoffControls(database:SqlDatabase,actor:WorkContext){const mode=await commercePackageEnforcementMode();if(mode==='disabled')return undefined;const access=await readPurchasedAccesses(database,mode,actor.companyId,['sales.crm','sales.marketing']),sales=(await Promise.all(['commerce.read','commerce.sales'].map(async permission=>hasPermission(actor,permission)&&await assignmentAllowed(database,actor,handoffKinds[permission])))).every(Boolean);return {sales,purchase:{newWork:access['sales.crm'].newWork&&access['sales.marketing'].newWork,settleExisting:access['sales.crm'].settleExisting&&access['sales.marketing'].settleExisting,history:access['sales.crm'].history&&access['sales.marketing'].history,revision:access['sales.crm'].revision}};}
export async function withMarketingPurchasedCommand<Result>(actor:WorkContext,command:{key:string;operation:string;target:MarketingPurchaseTarget;existing?:boolean;purpose:CapabilityPurpose;sources?:readonly MarketingPurchaseTarget[];finance?:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await commercePackageEnforcementMode(),owner=(await holdingResources(actor.holdingId)).write;if(mode==='disabled')return run(owner);if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'MARKETING_TRANSACTION_REQUIRED','Marketing requires its original owned Holding transaction.');
 try{return await owner.transaction(async database=>{
  const locks=companyPurchaseReadLocks(database,actor.companyId);await executeWithNativeEffects(database,[locks[0],...await marketingPurchaseSourceReadLocks(database),...locks.slice(1)],{db:database,companyId:actor.companyId,userId:actor.userId,assignmentId:actor.assignmentId,key:command.key,now:Date.now()});
  const key=`marketing-purchase:${randomUUID()}`,prior=await nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior',{commandId:command.key,operation:command.operation,recordId:command.target.id,actorId:actor.userId,userId:actor.userId,companyId:actor.companyId},database),purpose=prior?'history' as const:command.purpose;
  await requireMarketingCurrentAuthority(database,actor,['records.read','records.write',...(command.finance?['finance.read']:[])],key);
  const before=command.existing||prior?await source(database,actor,command.target):undefined,sources=await Promise.all((command.sources??[]).map(async target=>({target,source:await source(database,actor,target)}))),scopes=[{companyId:actor.companyId,capability:'sales.marketing',purpose},...(command.finance?[{companyId:actor.companyId,capability:'finance.accounting',purpose:'history' as const}]:[])],boundaries=await Promise.all(scopes.map(async (scope,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,mode,`${key}:${index}`,scope))!})));
  for(const scope of scopes)await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));const result=await run(database);await flushFinanceDeferredEffects(database);const after=await source(database,actor,command.target);
  if(before&&before.witness!==after.witness)throw new ApiError(409,'MARKETING_SOURCE_CHANGED','The original Marketing source changed before commit.');for(const item of sources)if((await source(database,actor,item.target)).witness!==item.source.witness)throw new ApiError(409,'MARKETING_SOURCE_CHANGED','The captured Marketing source changed before commit.');
  await requireMarketingCurrentAuthority(database,actor,['records.read','records.write',...(command.finance?['finance.read']:[])],key);const observed=await runPurchaseBoundary(database,[...(await Promise.all(boundaries.map(async item=>[...item.boundary.after, await nativeClearCommandAssertions(database, actor.companyId, item.key)]))).flat()]);boundaries[0]?.boundary.observe?.(observed);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
