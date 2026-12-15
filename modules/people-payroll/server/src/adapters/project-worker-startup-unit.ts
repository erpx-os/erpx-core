import 'server-only';
import {PP_LOCK_TABLE_PROJECT_STARTUP, ppLockRows} from './pp-lock-tail-r68-native';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {requireCompanyAuthority} from '@erpx/operations-server/public/staff-policy';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {lockPackageSettlementSources,packageWriterFence} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks,checkPurchasedCapability,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {projectWorkerOrganizationSourceLocks} from '@erpx/organization-server/public/project-worker-startup-sources';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {registerProjectWorkerUnit,projectWorkerOwnedSelfDirectory,projectWorkerSelfDirectoryImage} from '@erpx/people-payroll-server/adapters/project-worker-startup-binding';
import {workerStartupSourcePolicy,type WorkerStartupConsumer} from '@erpx/people-payroll-server/adapters/project-worker-startup-source-sql';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE,PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER,PP_LOCK_PROJECT_WORKER_SOURCES_SHARE,PP_LOCK_PROJECT_WORKER_SOURCES_WRITER} from './pp-lock-tail-r68-native';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
export const projectWorkerSourceChanged=(consumer:WorkerStartupConsumer='projects')=>new ApiError(409,workerStartupSourcePolicy(consumer).errorPrefix+'SOURCE_CHANGED','The selected Company account, worker or reviewed placement changed. Reload this worker preparation.');
export const projectWorkerContextChanged=(consumer:WorkerStartupConsumer='projects')=>new ApiError(409,workerStartupSourcePolicy(consumer).errorPrefix+'CONTEXT_CHANGED','The selected Company account or worker preparation changed. Keep the draft and review it again.');
function projectWorkerAuthorityImage(actor:WorkContext){return JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam]);}
async function authorityRetainsOwnedDirectoryEffect(database:SqlDatabase,before:WorkContext,after:WorkContext,consumer:WorkerStartupConsumer){
 const effect=projectWorkerOwnedSelfDirectory(database,before);if(!effect||before.iam?.personId!==null||after.iam?.personId!==effect.proof.personId||!effect.image)return false;
 // Compare every authority field unchanged except this proven own-result
 // Person projection. No modified actor is passed to an authorization call.
 const expected=JSON.stringify([before.holdingId,before.companyId,before.branchId,before.departmentId,before.userId,before.assignmentId,before.role,before.authority??null,{...before.iam,personId:effect.proof.personId}]);
 if(expected!==projectWorkerAuthorityImage(after)||effect.image!==await projectWorkerSelfDirectoryImage(database,before,effect.proof))return false;
 return !!await nativePeoplePayrollReadAll(consumer==='projects'?'people_payroll_rd_project_worker_owned_source_projects':'people_payroll_rd_project_worker_owned_source_learn',[effect.operation,before.userId,effect.key,before.companyId,before.userId,effect.proof.personId,effect.proof.engagementId,JSON.stringify(effect.proof)],database).then(result=>result.results[0]??null);
}
/** Query-free, package first and receipt before any original receipt-first
 * disabled Directory/lifecycle writer. No source table is upgraded after a read. */
export async function projectWorkerSourceLocks(database:SqlDatabase,writer=false){
 if(writer)await lockPackageSettlementSources(database);else await database.batch([packageWriterFence(database)]);
 await nativePpLock(writer?PP_LOCK_PROJECT_WORKER_RECEIPTS_WRITER:PP_LOCK_PROJECT_WORKER_RECEIPTS_SHARE,[]).withContext({db:database}).run();
 await nativePpLock(writer?PP_LOCK_PROJECT_WORKER_SOURCES_WRITER:PP_LOCK_PROJECT_WORKER_SOURCES_SHARE,[]).withContext({db:database}).run();
 await database.batch(projectWorkerOrganizationSourceLocks(database,writer));
 await ppLockRows(PP_LOCK_TABLE_PROJECT_STARTUP, [], database);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);
}
async function projectWorkerSchemaAvailable(database:SqlDatabase,consumer:WorkerStartupConsumer='projects'){const policy=workerStartupSourcePolicy(consumer);return !!await nativePeoplePayrollReadAll<{ready:boolean}>('people_payroll_rd_project_worker_schema',[policy.starterTable,policy.placementTable],database).then(result=>result.results[0]?.ready);}
async function requireProjectWorkerAuthority(database:SqlDatabase,actor:WorkContext,consumer:WorkerStartupConsumer='projects'){
 requirePermission(actor,'people.manage');requirePermission(actor,'organization.manage');
 if(actor.beta||actor.scope.kind!=='holding'||actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_HR_REQUIRED','Use a current Company HR and Organization assignment.');
 const current=await requireQueuedCommandAuthority(database,actor,'people.manage');requirePermission(current,'organization.manage');
 if(current.companyId!==actor.companyId||current.scope.kind!=='holding'||current.branchId||current.departmentId)throw new ApiError(403,'COMPANY_HR_REQUIRED','Use a current Company HR and Organization assignment.');
 await requireCompanyAuthority(database,current);
 for(const feature of workerStartupSourcePolicy(consumer).releases)await assertProductionModuleEnabled(database,actor.companyId,feature);
 return current;
}
type Unit={database:SqlDatabase;actor:WorkContext;guard:(check:()=>Promise<void>)=>void;schemaAvailable:boolean};
/** Closed commands register the actual original owner snapshots. Cleanup and
 * deferred effects finish before all final read-only source/authority checks. */
export async function withWorkerStartupUnit<Result>(consumer:WorkerStartupConsumer,actor:WorkContext,purpose:CapabilityPurpose|((database:SqlDatabase)=>Promise<CapabilityPurpose>),run:(unit:Unit)=>Promise<Result>,write=false){
 const policy=workerStartupSourcePolicy(consumer),projectWorkerCapabilities=policy.capabilities,owner=(await holdingResources(actor.holdingId)).write;
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'TRANSACTION_REQUIRED','Project worker preparation requires its owned Holding transaction.');
 try{return await owner.transaction(async database=>{
  await projectWorkerSourceLocks(database,write);await database.batch(companyPurchaseReadLocks(database,actor.companyId).slice(1));
  const current=await requireProjectWorkerAuthority(database,actor,consumer),schemaAvailable=await projectWorkerSchemaAvailable(database,consumer);
  if(write&&!schemaAvailable)throw new ApiError(503,policy.errorPrefix+'SCHEMA_REQUIRED','Apply the reviewed worker preparation schema before making changes.');
  const actualPurpose=typeof purpose==='function'?await purpose(database):purpose;
  for(const capability of projectWorkerCapabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:actualPurpose});
  const key=`project-worker:${randomUUID()}`,boundaries=write?await Promise.all(projectWorkerCapabilities.map(async (capability,index)=>({key:`${key}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${key}:${index}`,{companyId:actor.companyId,capability,purpose:actualPurpose}))!}))) :[];
  if(boundaries.length)await runPurchaseBoundary(database, boundaries.flatMap(item=>item.boundary.before));
  const release=registerProjectWorkerUnit(database,current,consumer),checks:(()=>Promise<void>)[]=[];
  try{
   const result=await run({database,actor:current,schemaAvailable,guard:check=>checks.push(check)});
   if(boundaries.length)await runPurchaseBoundary(database, boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));
   if(write)await flushFinanceDeferredEffects(database);
   const final=await requireProjectWorkerAuthority(database,current,consumer);if(projectWorkerAuthorityImage(current)!==projectWorkerAuthorityImage(final)&&!await authorityRetainsOwnedDirectoryEffect(database,current,final,consumer))throw projectWorkerContextChanged(consumer);
   for(const check of checks)await check();
   for(const capability of projectWorkerCapabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:actualPurpose});
   return result;
  }finally{release();}
 });}catch(error){if(String(error).includes(policy.errorPrefix+'SOURCE_CHANGED'))throw projectWorkerSourceChanged(consumer);throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

