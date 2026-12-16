import 'server-only';
import {commandReceiptPrior} from './pp-read-tail-r53-native';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {captureJobAuthority} from '@erpx/identity-access-server/public/iam-jobs';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {companyPurchaseReadLocks, checkPurchasedCapability, primePurchaseBoundary, runPurchaseBoundary, purchaseCommandFailure, readPurchasedAccess} from '@erpx/commercial-server/public/purchase-boundary-client';
import {peoplePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {requirePeopleCurrentAuthority} from '@erpx/people-payroll-server/adapters/people-purchases';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {peopleEvaluationTaskSourceLocks,peopleEvaluationTaskSourceImage} from '@erpx/operations-server/public/people-evaluation-work-facts';
import {peopleEvaluationProjectSourceLocks,peopleEvaluationProjectSourceImage} from '@erpx/projects-server/public/people-evaluation-facts';
import {peopleEvaluationLearningSourceLocks,peopleEvaluationLearningSourceImage} from '@erpx/learning-server/public/people-evaluation-facts';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativePpLock} from './native-people-payroll-command';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';


/** Evaluation/compensation source writer leases establish no data snapshot. */
export function performanceSourceReadLocks(database:SqlDatabase){return [nativePpLock('pp_lock_performance_source_tables',[]).withContext({db:database})];}
export function performanceSourceImage(database:SqlDatabase,companyId:string){return nativePeoplePayrollReadAll<{image:string}>('people_payroll_rd_performance_source_image',Array(14).fill(companyId),database).then(result=>result.results[0]?.image??null);}
async function referenceSourceLeases(database:SqlDatabase){await peopleEvaluationTaskSourceLocks(database);await database.batch([...await peopleEvaluationProjectSourceLocks(database),...peopleEvaluationLearningSourceLocks(database)]);}
async function referenceSourceImage(database:SqlDatabase,actor:WorkContext){const tasks=await peopleEvaluationTaskSourceImage(database,actor),projects=await peopleEvaluationProjectSourceImage(database,actor),learning=await peopleEvaluationLearningSourceImage(database,actor);return JSON.stringify({tasks,projects,learning});}
async function completeSourceImage(database:SqlDatabase,actor:WorkContext){return JSON.stringify({native:await performanceSourceImage(database,actor.companyId),references:await referenceSourceImage(database,actor)});}
export async function requirePerformanceHistory(database:SqlDatabase,actor:WorkContext){const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return;await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:'people.performance',purpose:'history'});await requirePeopleCurrentAuthority(database,actor,`performance-read:${randomUUID()}`);}
export async function performancePurchaseControls(actor:WorkContext,database?:SqlDatabase){const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return undefined;const access=await readPurchasedAccess(database??(await holdingResources(actor.holdingId)).write,mode,{companyId:actor.companyId,capability:'people.performance'});return {newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision};}
export async function withPerformancePurchasedRead<Result>(actor:WorkContext,run:(database?:SqlDatabase)=>Promise<Result>,provided?:SqlDatabase){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return run(provided);const owner=provided??(await holdingResources(actor.holdingId)).write;
 if(!isTransactionalSqlDatabase(owner)){await requirePerformanceHistory(owner,actor);return run(owner);}
 return owner.transaction(async database=>{await lockPackageSettlementSources(database);await referenceSourceLeases(database);await database.batch(performanceSourceReadLocks(database));await lockQueuedCommandAuthority(database);await database.batch(companyPurchaseReadLocks(database,actor.companyId).slice(1));await requirePerformanceHistory(database,actor);const witness=await completeSourceImage(database,actor),result=await run(database);await flushFinanceDeferredEffects(database);await requirePerformanceHistory(database,actor);if(await completeSourceImage(database,actor)!==witness)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','The Evaluation source changed during its read.');return result;});
}
/** Complete normal Evaluation commands retain their actual input/receipt,
 * original independent review and compensation money effects in this unit. */
export async function withPerformancePurchasedCommand<Result>(actor:WorkContext,command:{key:string;operation:string;purpose:CapabilityPurpose|((database:SqlDatabase)=>Promise<CapabilityPurpose>)},run:(database:SqlDatabase|undefined,current:WorkContext)=>Promise<Result>){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return run(undefined,actor);const owner=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'PERFORMANCE_TRANSACTION_REQUIRED','Evaluation requires its original Holding transaction.');
 try{return await owner.transaction(async database=>{
  const locks=companyPurchaseReadLocks(database,actor.companyId);await lockPackageSettlementSources(database);await referenceSourceLeases(database);await database.batch(performanceSourceReadLocks(database));await lockQueuedCommandAuthority(database);await database.batch(locks.slice(1));
  const current=await captureJobAuthority(database,actor),context=JSON.stringify(current),prior=await commandReceiptPrior(database,command.key,command.operation,actor.userId,actor.companyId),purpose=prior?'history' as const:typeof command.purpose==='function'?await command.purpose(database):command.purpose,scope={companyId:actor.companyId,capability:'people.performance',purpose},key=`performance-purchase:${randomUUID()}`;
  await checkPurchasedCapability(database,mode,scope);await requirePeopleCurrentAuthority(database,current,key);const boundary=(await primePurchaseBoundary(database,mode,key,scope))!;await runPurchaseBoundary(database, boundary.before);const reference=await referenceSourceImage(database,current),result=await run(database,current),witness=await performanceSourceImage(database,current.companyId);
  await flushFinanceDeferredEffects(database);if(JSON.stringify(current)!==context)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','The selected Evaluation context changed before completion.');await requirePeopleCurrentAuthority(database,current,key);
  // Retained cycle closure must still describe the same stored frozen cycle
  // after all native effects, including an immediate new unfinished review.
  if(!prior&&purpose==='settle-existing'&&typeof command.purpose==='function'&&await command.purpose(database)!==purpose)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','The retained Evaluation closure changed before completion.');
  if(await performanceSourceImage(database,current.companyId)!==witness||await referenceSourceImage(database,current)!==reference)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','The original Evaluation or compensation source changed before completion.');const observed=await runPurchaseBoundary(database, [...boundary.after,clearWorkflowCommandAssertions(database, key)]);boundary.observe?.(observed);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

/** Closing or reaffirming a stored unchanged cycle is retained settlement.
 * Unfinished assessments stay blocked, including already-closed legacy cycles;
 * this does not reopen them or waive the original frozen-cycle rule. */
export async function performanceDefinitionPurpose(database:SqlDatabase,actor:WorkContext,input:unknown):Promise<CapabilityPurpose>{
 if(!hasPermission(actor,'organization.manage')||!hasPermission(actor,'people.manage'))return 'new-work';
 if(!input||typeof input!=='object'||!('id'in input)||typeof input.id!=='string'||!('kind'in input)||input.kind!=='cycle'||!('data'in input)||!input.data||typeof input.data!=='object')return 'new-work';
 const data=input.data;if(!('status'in data)||data.status!=='closed')return 'new-work';
 const row=await nativePeoplePayrollReadAll<{payload_json:string;unfinished:boolean}>('people_payroll_rd_performance_definition_cycle',[input.id,actor.companyId],database).then(result=>result.results[0]??null);if(!row)return 'new-work';
 const prior:unknown=JSON.parse(row.payload_json);if(!prior||typeof prior!=='object'||!('status'in prior))return 'new-work';
 const stable=(value:object)=>JSON.stringify(Object.entries(value).filter(([key])=>key!=='status').sort(([a],[b])=>a.localeCompare(b)));
 if(stable(prior)!==stable(data))return 'new-work';
 if(row.unfinished)throw new ApiError(409,'PERFORMANCE_CYCLE_OBLIGATIONS_REMAIN','Finish the original assessment reviews before closing their annual cycle.');
 return 'settle-existing';
}

/** Existing queued work needs settlement authority before provider access and
 * again in its original final native effects; history alone starts no job. */
export async function performanceJobEffects(database:SqlDatabase,actor:WorkContext){const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return [];const scope={companyId:actor.companyId,capability:'people.performance',purpose:'settle-existing' as const};await checkPurchasedCapability(database,mode,scope);await requirePeopleCurrentAuthority(database,actor,`performance-job-current:${randomUUID()}`);const key=`performance-job-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;return [...boundary.before,...boundary.after,clearWorkflowCommandAssertions(database, key)];}
export async function performanceExecutionSourceImage(database:SqlDatabase,actor:WorkContext){return await peoplePackageEnforcementMode()==='disabled'?undefined:completeSourceImage(database,actor);}

/** No SQL transaction spans the provider call. Its final result owns a new
 * source-first unit and compares the image taken BEFORE the latest AI source
 * was read. Statements are built inside this exact unit, never copied from a
 * pool or accepted from an arbitrary caller transaction. */
export async function withPerformanceAiResult(actor:WorkContext,owner:SqlDatabase,expected:string|null|undefined,run:(database:SqlDatabase)=>Promise<void>,after:(database:SqlDatabase)=>Promise<void>){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled'){await run(owner);return;}
 if(!isTransactionalSqlDatabase(owner)||!expected)throw new ApiError(503,'PERFORMANCE_TRANSACTION_REQUIRED','Evaluation AI completion requires its source Holding transaction.');
 try{await owner.transaction(async database=>{
  await lockPackageSettlementSources(database);await referenceSourceLeases(database);await database.batch(performanceSourceReadLocks(database));await lockQueuedCommandAuthority(database);await database.batch(companyPurchaseReadLocks(database,actor.companyId).slice(1));
  const context=JSON.stringify(actor),scope={companyId:actor.companyId,capability:'people.performance',purpose:'settle-existing' as const};await checkPurchasedCapability(database,mode,scope);await requirePeopleCurrentAuthority(database,actor,`performance-ai:${randomUUID()}`);
  if(await completeSourceImage(database,actor)!==expected)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','Evaluation evidence changed before the AI result could be recorded.');
  const reference=await referenceSourceImage(database,actor);await run(database);const witness=await performanceSourceImage(database,actor.companyId);await flushFinanceDeferredEffects(database);
  if(JSON.stringify(actor)!==context||await performanceSourceImage(database,actor.companyId)!==witness||await referenceSourceImage(database,actor)!==reference)throw new ApiError(409,'PERFORMANCE_SOURCE_CHANGED','Evaluation or Payroll source changed while completing the AI result.');
  await requirePeopleCurrentAuthority(database,actor,`performance-ai-final:${randomUUID()}`);await checkPurchasedCapability(database,mode,scope);await after(database);
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
