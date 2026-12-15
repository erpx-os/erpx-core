import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/adapters/native-command-assertions';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {lockQueuedCommandAuthority,requireQueuedAccountAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {privateFileDenialAuthoritySourceLocks} from '@erpx/identity-access-server/public/private-file-denial-authority';
import {companyPurchaseReadLocks,checkPurchasedCapability,readPurchasedAccess,primePurchaseBoundary,runPurchaseBoundary,purchaseCommandFailure} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {attachmentPrivateReadSourceLocks} from '@erpx/files-server/public/private-attachment-reads';
import type {MessagingPurchaseControls} from '@erpx/collaboration-ui/lib/messaging-purchases';
import {nativeOwnerReadFirst} from './native-owner-read';
import {COLLABORATION_LOCK_MESSAGING_SOURCES,nativeCollaborationLock} from './native-collaboration-lock';
type Command={key:string;operation:string;id:string;purpose:CapabilityPurpose|((database:SqlDatabase)=>Promise<CapabilityPurpose>);team?:boolean;privateFiles?:boolean;companyScope?:boolean;alwaysOwned?:boolean;isReplay?:(database:SqlDatabase)=>Promise<boolean>};
type Unit={companyId:string;actorKey:string;checks:Array<()=>Promise<void>>;targets:Set<string>};
const units=new WeakMap<SqlDatabase,Unit>();
const actorKey=(actor:WorkContext)=>JSON.stringify([actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam??null]);
export async function requireMessagingCurrentAccount(database:SqlDatabase,actor:WorkContext){if(await appsPackageEnforcementMode()!=='disabled')await requireQueuedAccountAuthority(database,actor);}
async function released(database:SqlDatabase,companyId:string){return !!await nativeOwnerReadFirst<boolean>(database,companyId,'messaging_purchase_released',[companyId],'allowed',{runtimePredicate:scheduledFeaturePredicate('message_release.company_id','collaboration')});}
export async function messagingPurchaseControls(database:SqlDatabase,actor:WorkContext):Promise<MessagingPurchaseControls|undefined>{
 const mode=await appsPackageEnforcementMode();if(mode==='disabled')return;await requireMessagingCurrentAccount(database,actor);const access=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'work.messages'}),ready=await released(database,actor.companyId);return {newWork:ready&&access.newWork,settleExisting:ready&&access.settleExisting,history:ready&&access.history,revision:access.revision};
}
export async function requireMessagingPurchase(database:SqlDatabase,actor:WorkContext,purpose:CapabilityPurpose){const mode=await appsPackageEnforcementMode();if(mode==='disabled')return;await requireQueuedAccountAuthority(database,actor);if(!await released(database,actor.companyId))throw new ApiError(403,'FEATURE_COMING_SOON','Messages is not released for this Company.');await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:'work.messages',purpose});}
export async function messagingSourceReadLocks(database:SqlDatabase,companyId:string,privateFiles=false){
 const purchase=companyPurchaseReadLocks(database,companyId),sources=await nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_SOURCES);await runPurchaseBoundary(database,[purchase[0],sources,...(privateFiles?[attachmentPrivateReadSourceLocks(database),...privateFileDenialAuthoritySourceLocks(database)]:[])]);await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(purchase.slice(1));
}
async function image(database:SqlDatabase,companyId:string,id:string,team=false,companyScope=false){const kind=team?'messaging_purchase_image_team':companyScope?'messaging_purchase_image_company':'messaging_purchase_image_room';return nativeOwnerReadFirst<string>(database,companyId,kind,[id,companyId,id,id,companyId],'image');}
/** Every source operation, including replay, uses the exact original actor in
 * its complete Holding unit. Arbitrary supplied SQL transactions are denied. */
export async function withMessagingPurchasedCommand<Result>(owner:SqlDatabase,actor:WorkContext,command:Command,run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await appsPackageEnforcementMode();if(mode==='disabled'&&!command.alwaysOwned)return run(owner);
 const registered=units.get(owner);if(registered){if(registered.companyId!==actor.companyId||registered.actorKey!==actorKey(actor))throw new ApiError(503,'MESSAGING_TRANSACTION_REQUIRED','Messages requires its original complete owner transaction.');return runGuarded(owner,registered);}
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'MESSAGING_TRANSACTION_REQUIRED','Messages requires its complete owned Holding transaction.');
 try{return await owner.transaction(async database=>{await messagingSourceReadLocks(database,actor.companyId,command.privateFiles);const unit:Unit={companyId:actor.companyId,actorKey:actorKey(actor),checks:[],targets:new Set()};units.set(database,unit);try{const result=await runGuarded(database,unit);await flushFinanceDeferredEffects(database);for(const check of unit.checks)await check();return result;}finally{units.delete(database);}});}catch(error){throw purchaseCommandFailure(error)??error;}
 async function runGuarded(database:SqlDatabase,unit:Unit){
  if(!command.companyScope)unit.targets.add(command.id);
  const replay=command.isReplay?await command.isReplay(database):!!await nativeOwnerReadFirst(database,actor.companyId,'messaging_command_receipt_replay',[command.key,command.operation,actor.userId,command.id,actor.companyId]),purpose=replay?'history' as const:typeof command.purpose==='function'?await command.purpose(database):command.purpose,scope={companyId:actor.companyId,capability:'work.messages',purpose},key=`messages-purchase:${randomUUID()}`,boundary=await primePurchaseBoundary(database,mode,key,scope);
  const bound=await requireQueuedAccountAuthority(database,actor);await requireMessagingPurchase(database,bound,purpose);if(boundary)await runPurchaseBoundary(database,boundary.before);const result=await run(database),completed=await image(database,actor.companyId,command.id,command.team,command.companyScope);
  unit.checks.push(async()=>{if(completed!==await image(database,actor.companyId,command.id,command.team,command.companyScope))throw new ApiError(409,'MESSAGING_SOURCE_CHANGED','The completed original conversation changed during deferred effects.');try{await requireQueuedAccountAuthority(database,bound);await requireMessagingPurchase(database,bound,purpose);}catch(error){if(command.operation==='messaging.upload'&&error instanceof ApiError&&error.code==='QUEUED_AUTHORITY_CHANGED')throw new ApiError(409,'CONFLICT','The record changed, a reference is unavailable, or this value already exists. Refresh and review again.');throw error;}const observations=await runPurchaseBoundary(database,[...(boundary?.after??[]),await nativeClearCommandAssertions(database, actor.companyId, key)]);boundary?.observe?.(observations);});return result;
 }
}

export function messagingOwnsAttachmentAction(database:SqlDatabase,actor:WorkContext,id:string){const unit=units.get(database);return !!unit&&unit.companyId===actor.companyId&&unit.actorKey===actorKey(actor)&&unit.targets.has(id);}
