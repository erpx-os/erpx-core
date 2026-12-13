import {ppRd32TwoColProjection} from './pp-read-tail-r32-sources';
import {ppRd36SinglePred} from './pp-read-tail-r36-sources';
import 'server-only';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requirePermission} from '@erpx/identity-access-server/public/iam-permissions';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {lockQueuedCommandAuthority,requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {lockPackageSettlementSources} from '@erpx/commercial-server/public/package-locks';
import {companyPurchaseReadLocks,checkPurchasedCapability,readPurchasedAccesses,purchaseCommandBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-command-boundary';
import {nativeTalentReadFirst,nativeTalentStatement} from '@erpx/talent-server/public/native-talent-read';
import {talentHirePeopleSourceReadLocks} from '@erpx/people-payroll-server/public/hire-purchase-sources';
import type {Source} from '@erpx/people-payroll-server/domain/people-handoffs';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { assertProductionModuleEnabled } from "@erpx/pms-server/public/feature-availability";
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {runPpEffects} from './native-people-payroll-effects';
import {PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE} from './pp-lock-tail-r68-native';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import type {HireHandoffPayGroupInput} from '@erpx/people-payroll-server/domain/hire-handoff-pay-group';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
const capability='recruit.offers',operation='people.pay-group.create';
const authorityImage=(actor:WorkContext)=>JSON.stringify([actor.iam?.queuedAssignmentVersion,actor.iam?.identityVersion,actor.iam?.roleRevision,actor.iam?.hrAppointmentVersion]);
export const hireHandoffPayGroupEnvelope=(handoffId:string,input:HireHandoffPayGroupInput)=>({hireHandoffId:handoffId,...input});
function originalCompanyAuthority(actor:WorkContext){requirePermission(actor,'people.manage');requirePermission(actor,'payroll.prepare');if(actor.branchId||actor.departmentId)throw new ApiError(403,'COMPANY_HR_SCOPE_REQUIRED','Use the original Company HR and payroll preparation assignment.');}
async function authority(database:SqlDatabase,actor:WorkContext){originalCompanyAuthority(actor);await requireQueuedCommandAuthority(database,actor,'people.manage');const current=await requireQueuedCommandAuthority(database,actor,'payroll.prepare');await assertProductionModuleEnabled(database,actor.companyId,'talent');await assertProductionModuleEnabled(database,actor.companyId,'people_payroll');return current;}
async function owner(actor:WorkContext){const database=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(database))throw new ApiError(503,'TRANSACTION_REQUIRED','Accepted hire preparation requires its owned Holding transaction.');return database;}
async function leases(database:SqlDatabase,companyId:string){const purchase=companyPurchaseReadLocks(database,companyId);await lockPackageSettlementSources(database);await runPpEffects(database,{companyId},[nativePpLock(PP_LOCK_HIRE_COMMAND_RECEIPTS_SRE,[]),nativeTalentStatement(database,"talent_rd_owner_source_locks",[]),...talentHirePeopleSourceReadLocks(database)]);await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await runPpEffects(database,{companyId},purchase.slice(1));}
function eligible(source:Source){return source.offer_status==='accepted'&&source.offer_version===source.source_offer_version&&source.candidate_status==='active'&&source.retention_until>=new Date().toISOString().slice(0,10)&&!!source.consent_evidence.trim()&&!!source.accepted_evidence?.trim();}
async function source(database:SqlDatabase,actor:WorkContext,id:string){const row=await nativeTalentReadFirst<Source>('talent_rd_hire_source_row',[id,actor.companyId],database),image=(await nativeTalentReadFirst<{image:string}>('talent_rd_handoff_source_image',[id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],database))?.image??null;if(!row||!image||row.offer_status!=='accepted')throw new ApiError(404,'HIRE_HANDOFF_NOT_FOUND','The original accepted hire handoff is unavailable.');return {row,image};}
const consumed=(database:SqlDatabase,actor:WorkContext,id:string)=>nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_hire_handoff_consumed',[id,actor.companyId],database).then(result=>result.results[0]);
const groups=(database:SqlDatabase,actor:WorkContext,currency:string)=>nativePeoplePayrollReadAll<{id:string}>('people_payroll_rd_hire_pay_groups',[actor.companyId,currency],database);
/** Minimal display decision, never a Payroll settings or directory grant. */
export async function canCreateHireHandoffPayGroup(actor:WorkContext,handoffId:string):Promise<boolean>{
 if(actor.branchId||actor.departmentId||!hasPermission(actor,'people.manage')||!hasPermission(actor,'payroll.prepare'))return false;
 try{const database=await owner(actor);return await database.transaction(async tx=>{await leases(tx,actor.companyId);await authority(tx,actor);const access=(await readPurchasedAccesses(tx,'enforced',actor.companyId,[capability]))[capability];if(!access.settleExisting)return false;const before=await source(tx,actor,handoffId),allowed=eligible(before.row)&&!await consumed(tx,actor,handoffId)&&!(await groups(tx,actor,before.row.currency)).results.length;await authority(tx,actor);await checkPurchasedCapability(tx,'enforced',{companyId:actor.companyId,capability,purpose:'history'});if((await source(tx,actor,handoffId)).image!==before.image)throw new ApiError(409,'HIRE_PAY_GROUP_SOURCE_CHANGED','The accepted hire changed while preparing its pay group.');return allowed;});}catch(error){if(error instanceof ApiError&&[401,403,404].includes(error.status))return false;throw error;}
}
/** Same-owner composition only; callers cannot supply a database or authority facts. */
export async function withHireHandoffPayGroupCommand<Result extends {id:string}>(actor:WorkContext,handoffId:string,input:HireHandoffPayGroupInput,key:string,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 originalCompanyAuthority(actor);const database=await owner(actor);
 try{return await database.transaction(async tx=>{
  await leases(tx,actor.companyId);const authorized=await authority(tx,actor),before=await source(tx,actor,handoffId),receipt=(await nativePeoplePayrollReadAll<{record_id:string}>('people_payroll_rd_hire_command_receipt',[key],tx)).results[0],purchase={companyId:actor.companyId,capability,purpose:receipt?'history' as const:'settle-existing' as const},fence=`hire-pay-group:${randomUUID()}`,boundary=purchaseCommandBoundary(tx,'enforced',fence,purchase)!;
  await checkPurchasedCapability(tx,'enforced',purchase);await runPurchaseBoundary(tx, boundary.before);let result:Result;
  if(receipt){const replay=await replayCommand<Result>(tx,actor,key,operation,receipt.record_id,hireHandoffPayGroupEnvelope(handoffId,input));if(!replay)throw new ApiError(409,'IDEMPOTENCY_CONFLICT','Review the original pay-group request.');result=replay;}
  else{
   if(!eligible(before.row)||before.row.offer_version!==input.expectedOfferVersion||before.row.candidate_version!==input.expectedCandidateVersion)throw new ApiError(409,'HIRE_HANDOFF_SOURCE_CHANGED','Review the current accepted offer and candidate before pay-group preparation.');
   if(await consumed(tx,actor,handoffId))throw new ApiError(409,'HIRE_HANDOFF_ALREADY_CONSUMED','This accepted hire is already consumed.');
   if(input.input.currency!==before.row.currency)throw new ApiError(422,'HIRE_PAY_GROUP_INVALID','The pay group must use the actual accepted offer currency.');
   if((await groups(tx,actor,before.row.currency)).results.length)throw new ApiError(409,'HIRE_PAY_GROUP_ALREADY_AVAILABLE','Choose the existing active same-currency Company pay group.');
   result=await run(tx);
  }
  const observed=await runPurchaseBoundary(tx, [...boundary.after,clearWorkflowCommandAssertions(tx, fence)]);boundary.observe?.(observed);
  await flushFinanceDeferredEffects(tx);const final=await authority(tx,actor);if(authorityImage(authorized)!==authorityImage(final))throw new ApiError(403,'QUEUED_AUTHORITY_CHANGED','The original HR preparation authority changed.');if((await source(tx,actor,handoffId)).image!==before.image)throw new ApiError(409,'HIRE_PAY_GROUP_SOURCE_CHANGED','The accepted hire changed before pay-group creation committed.');
  const actual=(await nativePeoplePayrollReadAll<{image:string}>('people_payroll_rd_hire_pay_group_image',[result.id,actor.companyId],tx)).results[0]?.image;if(!actual)throw new ApiError(409,'HIRE_PAY_GROUP_SOURCE_CHANGED','The original Company pay group is unavailable.');
  if(!receipt){const row=JSON.parse(actual) as Record<string,unknown>,expected=input.input;if(row.name!==expected.name||row.country_code!==expected.countryCode||row.currency!==expected.currency||row.frequency!==expected.frequency||row.timezone!==expected.timezone||Number(row.overtime_multiplier_bps)!==expected.overtimeMultiplierBps||row.proration_method!==expected.prorationMethod||row.status!=='active'||row.created_by!==actor.userId||(await groups(tx,actor,before.row.currency)).results.some(group=>group.id!==result.id))throw new ApiError(409,'HIRE_PAY_GROUP_SOURCE_CHANGED','The actual created Company pay group changed before commit.');}
  await checkPurchasedCapability(tx,'enforced',purchase);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}
