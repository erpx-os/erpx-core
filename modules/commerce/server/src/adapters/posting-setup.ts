import 'server-only';
import { commerceBuiltStamp, commerceRolloutHead, isCommerceEngScheduledFragment, isCommerceProdScheduledFragment, nativeCommerceGuard, nativeCommerceReadFirst } from './native-commerce-read';
import { COMMERCE_LOCK_SETTINGS_WRITER, nativeCommerceLockContract } from './native-commerce-lock';

import { nativePostingCommit } from '@erpx/commerce-server/adapters/native-owner-write';
import {createHash,randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import { engineeringVerificationContext, engineeringVerificationPredicate } from "@erpx/platform-administration-server/public/engineering-verification";
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {holdingResources} from '../../../../../platform/runtime/server/src/public/runtime';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {companyPurchaseReadLocks,readPurchasedAccesses,checkPurchasedCapability,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import {nativeCommercialCapabilityPredicate}from '@erpx/commercial-server/adapters/native-owner-read';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {requireCommercePostingFinanceAuthority,commercePostingFinanceSourceReadLocks,commercePostingFinanceReferences,validateCommercePostingFinanceReferences} from '@erpx/finance-server/public/commerce-posting-setup';
import {replayCommand} from '@erpx/workflow-server/public/commands';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {commerceCompleteOwnerSourceReadLocks} from '@erpx/commerce-server/adapters/owner-source-locks';
import {commercePostingPrerequisiteState} from '@erpx/commerce-server/adapters/posting-prerequisite-sources';
import {createCommercePostingSetup} from '@erpx/commerce-server/application/posting-setup';
import {commercePostingSetupSchema,type CommercePostingSetupInput,type CommercePostingSetupConfiguration,type CommercePostingSetupResult,type CommercePostingSetupView} from '@erpx/commerce-server/domain/posting-setup';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';

const operation='commerce.posting-setup.initialize',capabilities=['supply.receiving','finance.inventory-valuation'] as const;
const columns={chartId:'chart_id',currency:'currency',receivableAccountId:'receivable_account_id',payableAccountId:'payable_account_id',revenueAccountId:'revenue_account_id',inventoryAccountId:'inventory_account_id',clearingAccountId:'clearing_account_id',cogsAccountId:'cogs_account_id',inputTaxAccountId:'input_tax_account_id',outputTaxAccountId:'output_tax_account_id',cashAccountId:'cash_account_id'} as const;
const fields=Object.keys(columns) as Array<keyof typeof columns>;
async function current(database:SqlDatabase,companyId:string):Promise<CommercePostingSetupConfiguration|null>{
 return nativeCommerceReadFirst<CommercePostingSetupConfiguration>('commerce_rd_posting_mapping_state', [companyId], database);
}
function mapping(input:CommercePostingSetupInput):CommercePostingSetupConfiguration{return Object.fromEntries(fields.map(field=>[field,input[field]])) as CommercePostingSetupConfiguration;}
function sameMapping(a:CommercePostingSetupConfiguration|null,b:CommercePostingSetupConfiguration){return a!==null&&fields.every(field=>a[field]===b[field]);}
function contextKey(actor:WorkContext,image:string){return createHash('sha256').update(JSON.stringify([actor.holdingId,actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam?.queuedAssignmentVersion??null,actor.iam?.identityVersion??null,actor.iam?.roleRevision??null,actor.iam?.hrAppointmentVersion??null,image])).digest('hex');}
async function leases(database:SqlDatabase,companyId:string){
 const purchase=companyPurchaseReadLocks(database,companyId);
 await executeWithNativeEffects(database,[purchase[0],...(await commerceCompleteOwnerSourceReadLocks(database)),...nativeCommerceLockContract(COMMERCE_LOCK_SETTINGS_WRITER,database),...commercePostingFinanceSourceReadLocks(database)],{db:database,companyId});
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
}
const unavailable=(companyId:string,reason:'authority-required'|'purchase-required'):CommercePostingSetupView=>({companyId,available:false,configured:null,version:null,canConfigure:false,contextKey:null,configuration:null,charts:[],accounts:[],unavailableReason:reason});
async function owner(actor:WorkContext){const write=(await holdingResources(actor.holdingId)).write;if(!isTransactionalSqlDatabase(write))throw new ApiError(503,'TRANSACTION_REQUIRED','Initial posting configuration requires its original Holding transaction.');return write;}
export async function commercePostingSetup(actor:WorkContext):Promise<CommercePostingSetupView>{
 if(actor.scope.kind!=='holding'||actor.branchId||actor.departmentId||!hasPermission(actor,'finance.read')||!hasPermission(actor,'finance.write'))return unavailable(actor.companyId,'authority-required');
 const write=await owner(actor);return write.transaction(async database=>{
  await leases(database,actor.companyId);const authority=await requireCommercePostingFinanceAuthority(database,actor);
  const access=await readPurchasedAccesses(database,'enforced',actor.companyId,capabilities);
  if(!capabilities.every(capability=>access[capability].history))return unavailable(actor.companyId,'purchase-required');
  const configuration=await current(database,actor.companyId),references=await commercePostingFinanceReferences(database,actor),canConfigure=!configuration&&!(await commercePostingPrerequisiteState(database,actor.companyId)).history&&capabilities.every(capability=>access[capability].newWork);
  const finalAuthority=await requireCommercePostingFinanceAuthority(database,actor);if(contextKey(finalAuthority,'')!==contextKey(authority,''))throw new ApiError(409,'COMMERCE_POSTING_CONTEXT_CHANGED','The selected Finance authority changed during setup discovery.');for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose:'history'});
  return {companyId:actor.companyId,available:true,configured:!!configuration,version:configuration?1:0,canConfigure,contextKey:contextKey(authority,references.image),configuration,unavailableReason:null,
   charts:references.charts.filter(row=>row.status==='active').map(row=>({id:row.id,name:row.name,baseCurrency:row.base_currency})),
   accounts:references.accounts.filter(row=>row.status==='active').map(row=>({id:row.id,chartId:row.chart_id,code:row.code,name:row.name,category:row.category,currency:row.currency,controlKind:row.control_kind}))};
 });
}
async function assertNoHistory(database:SqlDatabase,companyId:string){
 const state=await nativeCommerceReadFirst<{history:boolean}>('commerce_rd_posting_history_state',[companyId,companyId,companyId,companyId],database);
 if(state?.history)throw new ApiError(409,'COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW','Existing Commerce source history needs its original owner reconciliation; initial setup cannot rebind it.');
}
export async function initializeCommercePostingSetup(actor:WorkContext,raw:unknown,key:string):Promise<CommercePostingSetupResult>{
 const write=await owner(actor);
 try{return await write.transaction(async database=>{
  await leases(database,actor.companyId);const authority=await requireCommercePostingFinanceAuthority(database,actor);
  const receipt=await nativeCommerceReadFirst('commerce_rd_posting_receipt',[key,operation,actor.userId,actor.companyId],database);
  const purpose=receipt?'history' as const:'new-work' as const,boundaryKey=`commerce-posting-setup:${randomUUID()}`;
  for(const capability of capabilities)await checkPurchasedCapability(database,'enforced',{companyId:actor.companyId,capability,purpose});
  const boundaries=await Promise.all(capabilities.map(async (capability,index)=>({key:`${boundaryKey}:${index}`,boundary:(await primePurchaseBoundary(database,'enforced',`${boundaryKey}:${index}`,{companyId:actor.companyId,capability,purpose}))!})));
  await runPurchaseBoundary(database,boundaries.flatMap(item=>item.boundary.before));
  const references=await commercePostingFinanceReferences(database,actor);
  let applied:CommercePostingSetupInput|undefined;
  const run=createCommercePostingSetup({
   replay:(input,command)=>replayCommand<CommercePostingSetupResult>(database,actor,command,operation,actor.companyId,input),current:()=>current(database,actor.companyId),contextKey:async()=>contextKey(authority,references.image),
   validate:async input=>{await validateCommercePostingFinanceReferences(database,actor,input);},assertNoHistory:()=>assertNoHistory(database,actor.companyId),
   commit:async(input,command)=>{applied=input;
   return nativePostingCommit(database,actor,command,operation,input,actor.companyId,1,{id:actor.companyId,status:'configured' as const,version:1 as const},'settings.initialize',[actor.companyId,...fields.map(field=>input[field])],[
    nativeCommerceGuard(database,command,'commerce-posting-absent','commerce_rd_guard_posting_absent',[actor.companyId]),
   ]);},
  });
  const result=await run(raw,key),input=applied??commercePostingSetupSchema.parse(raw);
  await flushFinanceDeferredEffects(database);const finalAuthority=await requireCommercePostingFinanceAuthority(database,actor);
  if(contextKey(finalAuthority,'')!==contextKey(authority,''))throw new ApiError(409,'COMMERCE_POSTING_CONTEXT_CHANGED','The selected Finance authority changed before configuration completed.');
  if(!sameMapping(await current(database,actor.companyId),mapping(input)))throw new ApiError(409,'COMMERCE_POSTING_SOURCE_CHANGED','The original Company posting mapping changed before completion.');
  if(applied){const after=await validateCommercePostingFinanceReferences(database,actor,input);if(after.image!==references.image)throw new ApiError(409,'COMMERCE_POSTING_SOURCE_CHANGED','The original accounting references changed before completion.');await assertNoHistory(database,actor.companyId);}
  await runPurchaseBoundary(database,boundaries.flatMap(item=>[...item.boundary.after,clearWorkflowCommandAssertions(database, item.key)]));
  return result;
 });}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

type CommercePostingSetupProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string};
/** Exact page discovery before Work role selection. This reads current native
 * authority and releases; it creates neither a WorkContext nor an assignment. */
export async function commercePostingSetupProductEntry(database:SqlDatabase,scope:CommercePostingSetupProductScope){
 if(scope.branchId||scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;
 try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))return null;throw error;}
 const access=await readPurchasedAccesses(database,'enforced',scope.companyId,capabilities);
 if(!capabilities.every(capability=>access[capability].history))return null;
 const scheduled=[scheduledFeaturePredicate('posting_entry_scope.company_id','procurement'),scheduledFeaturePredicate('posting_entry_scope.company_id','finance')],purchases=await Promise.all(capabilities.map(capability=>nativeCommercialCapabilityPredicate('posting_entry_scope.company_id',capability,'history','posting_entry_clock.now_ms'))).catch(()=>null);
 const scheduledTrue=scheduled.every(fragment=>fragment==='TRUE');
  // Validated scheduled-fragment channel (PMS/legal precedent): each
  // PMS-rendered fragment must match its exact contract shape - rollout
  // head, segment tail, single rollout, no foreign segments - before it
  // dispatches to a planner kind. Anything else fails closed below.
  const rolloutHeads=await Promise.all(['procurement','finance'].map(moduleId=>commerceRolloutHead('posting_entry_scope.company_id',moduleId)));
  const purchasesValid=purchases!==null&&purchases.every(fragment=>fragment.startsWith('(')&&fragment.includes('company_package_history_rights'));
  // Production scheduled form: no engineering attestation and the
  // unbuilt-artifact FALSE acceptance segments.
  const scheduledProd=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduled.every((fragment,index)=>isCommerceProdScheduledFragment(fragment,rolloutHeads[index]!))&&purchasesValid;
  // Built form: stamped acceptance EXISTS in both segments carrying the
  // same stamp, no engineering attestation. The Rust planner substitutes
  // its compiled artifact stamp and fails closed when unbuilt.
  const builtStamps=scheduled.map((fragment,index)=>commerceBuiltStamp(fragment,rolloutHeads[index]!));
  const scheduledBuilt=process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&builtStamps.every(stamp=>stamp!==undefined)&&builtStamps[0]===builtStamps[1]&&purchasesValid;
   // Engineering form: compact literals from the attestation context; the
  // planner reconstructs each wrapped segment (request stays far under the
  // plan-route cap). Unbuilt artifacts fail closed in the planner.
  const engContext=process.env.NODE_ENV==='production'?engineeringVerificationContext():null;
  const engFragments=engContext!==null?await Promise.all(scheduled.map(fragment=>isCommerceEngScheduledFragment(fragment,'posting_entry_scope.company_id'))):[];
  const scheduledEng=engContext!==null&&engFragments.every(Boolean)&&purchasesValid;
const entryBinds=[scope.companyId,scope.assignmentId,scope.userId,scope.role,scope.assignmentVersion,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.userId,scope.role,scope.assignmentId,scope.userId,scope.role];
 const engValues=engContext?[...entryBinds,engContext.run,engContext.sourceFingerprint,engContext.fileManifestSha256,engContext.nativeRoster?'roster':'db',...(engContext.nativeRoster?[engContext.nativeRoster.postmasterStartedMs,engContext.nativeRoster.entries.filter(e=>/^H00[1-3]_DB$/.test(e.binding)).map(e=>`${e.token}:${e.oid}`).join(',')]:[])]:entryBinds;
 const current=scheduledTrue?await nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_posting_setup_product_entry',entryBinds,database):scheduledProd?await nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_posting_setup_product_entry_scheduled',entryBinds,database):scheduledBuilt?await nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_posting_setup_product_entry_built',entryBinds,database):scheduledEng?await nativeCommerceReadFirst<Record<string,unknown>>('commerce_rd_posting_setup_product_entry_eng',engValues,database):await Promise.reject(new ApiError(503,'COMMERCE_POSTING_ENTRY_UNAVAILABLE','The posting setup entry could not be planned.'));
 return current?{revision:createHash('sha256').update(JSON.stringify([scope.companyId,scope.assignmentId,scope.assignmentVersion,scope.role,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,access[capabilities[0]].revision])).digest('hex'),purchasePurpose:'history' as const}:null;
}
