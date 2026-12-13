import{current,actualSources,capabilities,type Source,type Command}from '@erpx/collaboration-server/adapters/work-social-draft-policy';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import { projectRead, purchasedReadWhere, pmsRead, socialOwnerModes, requireWorkSocialRead, actorKey, clock } from '@erpx/collaboration-server/adapters/work-social-read-policy';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/adapters/native-command-assertions';
import { nativeOwnerWriteSystem, nativeOwnerWriteSystemUnscoped } from '@erpx/collaboration-server/adapters/native-owner-write';
import{units,type SocialUnit}from '@erpx/collaboration-server/adapters/work-social-unit-state';
import 'server-only';
import { randomUUID } from 'node:crypto';
import type { SqlDatabase, SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeSystemNotificationStatement } from './native-system-notification';
import { nativeInboxSqlFragment } from './native-inbox-statements';
/** Owner-planned read: no SQL text from the caller, executed on its own unit. */
const ownerRead = (db: SqlDatabase, company: string, kind: string, values: unknown[]): Promise<SqlStatement> =>
    nativeSystemNotificationStatement(db, company,
        { userId: '', recordType: '', recordId: '', recordVersion: 0, message: '', kind, values_json: JSON.stringify(values) }, '', 0);
import {isTransactionalSqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {lockWorkOperationsSettlementSources} from '@erpx/operations-server/public/work-package-obligation-sources';

import { projectSocialSourceReadLocks } from '@erpx/projects-server/public/social-purchase-sources';
import { socialProjectAudienceSource } from '@erpx/projects-server/public/collaboration-home-sources';
import {socialPmsSourceReadLocks} from '@erpx/pms-server/public/social-source-facts';
import { pmsSocialSourcePurchaseScopes } from '@erpx/pms-server/public/social-source-purchases';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";

import {lockQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';

import { nativeCollaborationCommit } from '@erpx/collaboration-server/adapters/native-command-commit';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import { checkPurchasedCapability, companyPurchaseReadLocks, purchaseCommandBoundary, runPurchaseBoundary, purchaseCommandFailure } from '@erpx/commercial-server/public/purchase-command-boundary';

import { operationalHandoverReceiptPredicate } from '@erpx/collaboration-server/adapters/work-social-source';
import {workTaskSocialAudienceSourceLocks} from '@erpx/collaboration-server/adapters/work-task-purchase-source';
import {COLLABORATION_LOCK_WORK_SOCIAL_SOURCES,nativeCollaborationLock} from './native-collaboration-lock';
import {sourceAccessSql} from '@erpx/collaboration-server/public/social-source-policy';
import {readablePost} from '@erpx/collaboration-server/adapters/social-source';
import {queuedSocialReplyAuthorityPredicate} from '@erpx/identity-access-server/public/queued-social-source-authority';
import {socialAiProviderSourceReadLocks,socialAiProviderSourceWitness} from '@erpx/agent-server/public/social-ai-source-locks';
import {aiSnapshotGuard} from '@erpx/agent-server/public/ai-providers';
import {socialAgentImageSource,socialAgentImageSourceReadLocks} from '@erpx/files-server/public/social-agent-image-sources';
import type {Reply} from '@erpx/collaboration-server/domain/social-agent';






/** The exact current actor and actual source purchase decision live in each
 * owner SELECT before its native LIMIT/cursor. Callers retain sourceAccessSql. */

/** Product entry always checks actual purchases even during legacy shadow or
 * disabled command rollout; this is not an enforcement-mode mutation. */

/** Minimal presentation flags use the same native source classifier. These
 * are advisory controls; every command repeats its original current guards. */

async function locks(database:SqlDatabase,companyId:string,privateImages=false,providerSources=false){
 await database.batch([companyPurchaseReadLocks(database,companyId)[0]]);await lockWorkOperationsSettlementSources(database);
 const social=await nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES);
 await database.batch([social,await workTaskSocialAudienceSourceLocks(database),projectSocialSourceReadLocks(database),socialPmsSourceReadLocks(database)]);if(providerSources)await socialAiProviderSourceReadLocks(database).run();if(privateImages)await socialAgentImageSourceReadLocks(database).run();await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(companyPurchaseReadLocks(database,companyId).slice(1));
}
async function target(database:SqlDatabase,actor:Pick<StaffActor,'companyId'>,command:Command){if(!command.id)return null;const kind=command.type==='post'?'work_social_target_post':command.type==='draft'?'work_social_target_draft':'work_social_target_story';return nativeOwnerReadFirst<string>(database,actor.companyId,kind,[command.id,actor.companyId],'image');}

async function actualAudienceProjects(database:SqlDatabase,actor:StaffActor,command:Command){
 if(command.audienceProjectId!==undefined)return command.audienceProjectId?[command.audienceProjectId]:[];
 if(!command.id||command.type==='story')return [];
 const rows=command.type==='post'?await nativeOwnerReadAll<{id:string}>(database,actor.companyId,'work_social_audience_by_post',[command.id,actor.companyId]):await nativeOwnerReadAll<{id:string}>(database,actor.companyId,'work_social_audience_by_draft_read',[command.id,actor.companyId,command.id,actor.companyId]);
 return [...new Set(rows.results.map(row=>row.id))];
}
async function sourceFacts(database:SqlDatabase,companyId:string,sources:Source[]){
 return nativeOwnerReadFirst<string>(database,companyId,'work_social_source_facts',[JSON.stringify(sources),companyId,companyId,companyId],'image');
}

async function image(database:SqlDatabase,actor:Pick<StaffActor,'companyId'>,command:Command,id?:string){
 const sourceId=id??command.id;if(!sourceId)return null;const postId=command.type==='post'?sourceId:command.type==='draft'?await nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_draft_post',[sourceId,actor.companyId],'id'):null;
 return nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_image',[await target(database,actor,{...command,id:sourceId}),postId,actor.companyId,postId,postId,postId,postId,postId,postId,actor.companyId,postId,postId,postId,postId,postId,postId,postId],'image');
}
async function inSocialUnit<Result>(owner:SqlDatabase,actor:StaffActor,run:(database:SqlDatabase)=>Promise<Result>,privateImages=false,providerSources=false){
 const existing=units.get(owner);if(existing){if(existing.companyId!==actor.companyId||existing.actorKey!==actorKey(actor)||privateImages&&!existing.imagesLeased||providerSources&&!existing.providerLeased)throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','The original same-context Social unit is required.');return run(owner);}
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','Social requires its original complete Holding transaction.');
 try{return await owner.transaction(async database=>{const unit:SocialUnit={providerLeased:providerSources,imagesLeased:privateImages,companyId:actor.companyId,actorKey:actorKey(actor),checks:[],images:[]};units.set(database,unit);try{await locks(database,actor.companyId,privateImages,providerSources);const result=await run(database);for(const image of unit.images)image.completed=await image.read();await flushFinanceDeferredEffects(database);for(const check of unit.checks)await check();return result;}finally{units.delete(database);}});}catch(error){throw purchaseCommandFailure(error)??error;}
}
/** Only complete owner transactions are accepted. Registered composition is
 * private and all final checks follow the complete original outer effect set. */
export async function withWorkSocialCommand<Result>(owner:SqlDatabase,actor:StaffActor,command:Command,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 const {work:mode,project,disabled}=await socialOwnerModes();if(disabled)return run(owner);
 return inSocialUnit(owner,actor,async database=>{
  const receipt=await nativeOwnerReadFirst<{operation:string;actor_id:string;record_id:string}>(database,actor.companyId,'work_social_command_receipt',[command.key]);
  if(receipt&&(receipt.operation!==command.operation||receipt.actor_id!==actor.userId))throw new ApiError(409,'IDEMPOTENCY_CONFLICT','This command key belongs to another original Social action.');
  const published=command.publishedDraftReplay&&command.id?await nativeOwnerReadFirst(database,actor.companyId,'work_social_published_replay_read',[command.id,actor.companyId,actor.userId]):null;
  const retained=command.operation==='work.handover.publish'&&command.id?await nativeOwnerReadFirst(database,actor.companyId,'work_social_handover_author_guard',[command.id,actor.companyId,actor.userId]):null;
  const purpose=receipt||published||retained?'history':command.purpose,key=`work-social:${randomUUID()}`,sources=await actualSources(database,actor,command),source=await sourceFacts(database,actor.companyId,sources),codes=await capabilities(database,actor,command,sources,purpose),scopes=[...codes.map(capability=>({mode:capability.startsWith('projects.')?project:mode,companyId:actor.companyId,capability,purpose})),...await pmsSocialSourcePurchaseScopes(database,actor,sources.filter(source=>source.kind==='pms_record').map(source=>source.id),purpose)],fences=scopes.flatMap((scope,index)=>{const boundary= purchaseCommandBoundary(database,scope.mode,`${key}:${index}`,scope);return boundary?[{...scope,key:`${key}:${index}`,boundary}]:[];});
  const audiences=await Promise.all((await actualAudienceProjects(database,actor,command)).map(async id=>({id,image:await socialProjectAudienceSource(database,actor,id)})));
  // The original private handover owner hides revoked sources before exposing
  // command authority. Final deferred authority checks still run in this unit.
  if(command.operation==='social.handover.acknowledge'&&command.id)await requireWorkSocialRead(database,actor,command.id);
  await current(database,actor,key);for(const fence of fences)await checkPurchasedCapability(database,fence.mode,{companyId:actor.companyId,capability:fence.capability,purpose});if(command.type==='post'&&command.id&&command.operation!=='work.handover.publish'&&command.operation!=='social.handover.acknowledge')await requireWorkSocialRead(database,actor,command.id);await runPurchaseBoundary(database,fences.flatMap(fence=>fence.boundary.before));
  const result=await run(database),resultId=result&&typeof result==='object'&&'id' in result&&typeof result.id==='string'?result.id:undefined,completedId=command.id??resultId,unit=units.get(database);if(!unit)throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','The registered complete Social unit is required.');const snapshot={read:()=>image(database,actor,command,completedId),completed:null as string|null};unit.images.push(snapshot);
  unit.checks.push(async()=>{for(const audience of audiences)if(audience.image!==null&&audience.image!==await socialProjectAudienceSource(database,actor,audience.id))throw new ApiError(409,'PROJECT_AUDIENCE_CHANGED','The original Project audience changed during deferred effects.');if(source!==await sourceFacts(database,actor.companyId,sources)||snapshot.completed!==await snapshot.read())throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The completed original Social content or native business source changed during deferred effects.');await current(database,actor,key);await pmsSocialSourcePurchaseScopes(database,actor,sources.filter(source=>source.kind==='pms_record').map(source=>source.id),purpose);const postId=command.type==='post'?completedId:command.type==='draft'&&completedId?await nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_draft_post',[completedId,actor.companyId],'id'):null;if(postId){await requireWorkSocialRead(database,actor,postId);const now=Date.now();if(!await nativeOwnerReadFirst(database,actor.companyId,'work_social_published_audience_guard',[postId,actor.companyId,actor.userId,now,now,actor.assignmentId]))throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original Social audience or record policy changed during deferred effects.');}const observations=await runPurchaseBoundary(database,[...(await Promise.all(fences.map(async fence=>[...fence.boundary.after, await nativeClearCommandAssertions(database, actor.companyId, fence.key)]))).flat()]);fences[0]?.boundary.observe?.(observations);});return result;
 },command.privateImages,command.providerSources);
}

/** This is invoked only by the original Operations typed handover adapter.
 * Freeform Social APIs cannot supply the private marker or mint its receipt. */
export async function withOperationsHandoverPurchaseUnit<Result extends {id:string;version:number}>(owner:SqlDatabase,actor:StaffActor,input:{date:string;body:string;sources:Array<Source&{sourceVersion:number}>;recipientIds:string[]},key:string,run:(database:SqlDatabase)=>Promise<Result>,recoverable=false):Promise<Result>{
 if((await socialOwnerModes()).disabled&&!recoverable)return run(owner);
 return inSocialUnit(owner,actor,async database=>{const unit=units.get(database),sources=input.sources.map(({kind,id})=>({kind,id})),id=`post-post-draft-${key}`;if(!unit||unit.handover)throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','A fresh original Operations handover unit is required.');unit.handover={key,id,sources};
  // The new recoverable entry records the complete original input even in
  // disabled mode. Old entrypoints retain their existing compatibility path.
  const before=recoverable?await sourceFacts(database,actor.companyId,sources):null,checkKey=`handover-recovery:${randomUUID()}`;if(recoverable)await current(database,actor,checkKey);
  return withWorkSocialCommand(database,actor,{key:`${key}-operations`,operation:'work.handover.publish',type:'post',id,sources,purpose:'new-work'},async tx=>{const result=await run(tx);if(result.id!==id)throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original typed handover identity changed.');await nativeCollaborationCommit(tx,actor,`${key}-operations`,'work.handover.publish',input,id,result.version,{...result,sourceBindings:sources},[]);
   if(recoverable){const read=()=>image(database,actor,{key,operation:'work.handover.publish',type:'post',id,purpose:'history'}),completed={read,completed:null as string|null};unit.images.push(completed);const receipts=async()=>((await ownerRead(database,actor.companyId,'work_social_receipts_witness',[key,`${key}-publish`,`${key}-operations`]))).first<string>('image'),originalReceipts=await receipts();await readablePost(database,actor,id);unit.checks.push(async()=>{if(before!==await sourceFacts(database,actor.companyId,sources)||completed.completed!==await read()||originalReceipts!==await receipts())throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original recovered handover source or immutable receipt changed during deferred effects.');await current(database,actor,checkKey);await readablePost(database,actor,id);});}
   return result;});
 });
}

/** Reserve/complete each native AI phase in its own owner unit. External
 * provider IO occurs between these calls, never inside a Holding transaction. */
export async function withWorkSocialAiPhase<Result>(owner:SqlDatabase,actor:StaffActor,phase:import("@erpx/collaboration-server/domain/social-ai-phase").SocialAiPhase,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 const {disabled}=await socialOwnerModes();if(disabled)return run(owner);
 const key=`social-ai:${phase.reservationId}:${phase.phase}`;
 const aiRows=async(database:SqlDatabase)=>(await ownerRead(database,actor.companyId,'work_social_ai_phase_image',[phase.reservationId,phase.reservationId,phase.reply?.id??null])).first<string>('image');
 const identity=(database:SqlDatabase)=>nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_ai_phase_identity',[phase.reservationId,phase.reservationId,phase.reply?.id??null],'image');
 const pending=async(database:SqlDatabase)=>{
  const row=await (await ownerRead(database,actor.companyId,'work_social_ai_phase_row',[phase.reservationId])).first<{actor_id:string;post_id:string;source_hash:string;actor_json:string|null;draft_state:string;company_id:string;usage_actor:string;usage_state:string}>();
  if(phase.phase==='reserve'){if(row)throw new ApiError(409,'AI_REQUEST_EXISTS','This original reservation already exists.');}
  else if(row){if(row.actor_id!==actor.userId||row.usage_actor!==actor.userId||row.company_id!==actor.companyId||row.post_id!==phase.postId||(phase.phase==='failure'?!['pending','failed'].includes(row.draft_state)||!['reserved','failed'].includes(row.usage_state):row.draft_state!=='pending'||row.usage_state!=='reserved')||phase.sourceHash&&row.source_hash!==phase.sourceHash||row.actor_json!==JSON.stringify({assignmentId:actor.assignmentId,role:actor.role,authority:actor.authority}))throw new ApiError(409,'AI_RESERVATION_CHANGED','The original AI reservation changed.');}
  else if(phase.phase!=='failure'||!phase.reply)throw new ApiError(409,'AI_RESERVATION_CHANGED','The original pending AI reservation is required.');
  if(phase.reply&&phase.phase!=='failure'&&!await nativeOwnerReadFirst(database,actor.companyId,'work_social_ai_reply_lease_guard',[phase.reply.id,actor.companyId,actor.userId,phase.postId,phase.reply.leaseToken,phase.reply.actorJson,phase.reply.ownerType,phase.reply.ownerId]))throw new ApiError(409,'AI_REPLY_LEASE_CHANGED','The original assistant lease changed.');
 };
 const providerCurrent=async(database:SqlDatabase)=>{if(!phase.provider||phase.phase==='failure')return;if(phase.provider.companyId!==actor.companyId)throw new ApiError(409,'AI_PROVIDER_CHANGED','The original provider Company changed.');await executeWithNativeEffects(database, [aiSnapshotGuard(database,key,phase.provider),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});};
 const perform=async(database:SqlDatabase)=>{
  await pending(database);await providerCurrent(database);const providerImage=phase.provider&&phase.phase!=='failure'?await socialAiProviderSourceWitness(database,phase.provider):null;const ownedFailureReply=phase.phase==='failure'&&phase.reply?await nativeOwnerReadFirst(database,actor.companyId,'work_social_agent_reply_lease_identity',[phase.reply.id,actor.companyId,actor.userId,phase.postId,phase.reply.leaseToken,phase.reply.actorJson,phase.reply.ownerType,phase.reply.ownerId]):null;const before=phase.phase==='reserve'?null:await identity(database),readImages=async()=>Promise.all((phase.images?.ids??[]).map(id=>socialAgentImageSource(database,{id,companyId:actor.companyId,postId:phase.postId,commentId:phase.images?.commentId??null}))),imageSources=phase.phase==='images'?await readImages():null,readOnlySource=phase.phase==='images'?await image(database,actor,{key,operation:'social.ai.images',type:'post',id:phase.postId,purpose:'settle-existing'}):null,readOnlyAi=phase.phase==='images'?await aiRows(database):null;if(imageSources?.some(row=>!row))throw new ApiError(404,'AI_IMAGE_ACCESS_CHANGED','An image is no longer available.');const result=await run(database);
  if(phase.phase==='reserve')await (await nativeOwnerWriteSystem(database,actor.companyId,'ai_draft_actor_backfill',[JSON.stringify({assignmentId:actor.assignmentId,role:actor.role,authority:actor.authority}),phase.reservationId,actor.userId,phase.postId],`ai-draft-actor-backfill:${phase.reservationId}`)).run();
  if(before!==null&&before!==await identity(database))throw new ApiError(409,'AI_RESERVATION_CHANGED','The original AI reservation identity changed during completion.');
  const unit=units.get(database);if(!unit)throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','The original AI phase requires its complete owner unit.');const snapshot={read:()=>aiRows(database),completed:null as string|null};unit.images.push(snapshot);
  unit.checks.push(async()=>{if(phase.provider&&phase.phase!=='failure'&&providerImage!==await socialAiProviderSourceWitness(database,phase.provider))throw new ApiError(409,'AI_PROVIDER_CHANGED','The original selected provider changed during the native AI phase.');await providerCurrent(database);if(readOnlySource!==null&&(readOnlySource!==await image(database,actor,{key,operation:'social.ai.images',type:'post',id:phase.postId,purpose:'settle-existing'})||readOnlyAi!==await aiRows(database)))throw new ApiError(409,'AI_IMAGE_ACCESS_CHANGED','The original AI source or reservation changed while its private bytes were buffered.');if(imageSources&&JSON.stringify(imageSources)!==JSON.stringify(await readImages()))throw new ApiError(409,'AI_IMAGE_ACCESS_CHANGED','The private image source changed while its bytes were buffered.');if(snapshot.completed!==await snapshot.read())throw new ApiError(409,'AI_RESERVATION_CHANGED','The completed AI reservation or reply changed during deferred effects.');const expected=phase.phase==='finish'?'ready':phase.phase==='failure'?'failed':'pending',usage=phase.phase==='finish'?'succeeded':phase.phase==='failure'?'failed':'reserved';if(!await (await ownerRead(database,actor.companyId,'work_social_ai_phase_state_guard',[phase.phase,phase.reservationId,phase.reservationId,actor.userId,phase.postId,actor.companyId,actor.userId,expected,usage,phase.phase,phase.phase,phase.sourceHash??null])).first())throw new ApiError(409,'AI_RESERVATION_CHANGED','The original AI phase did not complete its expected state.');if(phase.reply&&(phase.phase!=='failure'||ownedFailureReply)&&!await nativeOwnerReadFirst(database,actor.companyId,'work_social_agent_reply_lease_state_guard',[phase.reply.id,actor.companyId,actor.userId,phase.postId,phase.reply.leaseToken,phase.reply.actorJson,phase.reply.ownerType,phase.reply.ownerId,phase.phase==='reserve'||phase.phase==='images'?'running':phase.phase==='finish'?'completed':'failed',phase.phase,phase.phase]))throw new ApiError(409,'AI_REPLY_LEASE_CHANGED','The original assistant lease did not complete its expected state.');});return result;
 };
 // Closing the exact failed native lease creates no content or permission. It
 // remains possible after revocation, so provider-billed usage cannot strand.
 if(phase.phase==='failure')return inSocialUnit(owner,actor,perform);
 return withWorkSocialCommand(owner,actor,{key,operation:`social.ai.${phase.phase}`,type:'post',id:phase.postId,purpose:phase.phase==='reserve'&&!phase.reply?'new-work':'settle-existing',...(phase.phase==='images'?{privateImages:true as const}:{}),...(phase.provider?{providerSources:true as const}:{})},perform);
}

/** Fixed actual pending reply alias, stored server-captured authority only.
 * No worker role selection or recipient approximation can admit a legacy row. */
async function queuedQuestionSourcePredicate(){return nativeInboxSqlFragment('system','work_social_question_source_predicate');}
async function queuedReplyRead(modes:Awaited<ReturnType<typeof socialOwnerModes>>){
 const questionSource=await queuedQuestionSourcePredicate();
 const project=modes.project==='enforced',pms=modes.pms==='enforced',work=modes.work==='enforced',purchase=work?await purchasedReadWhere(project,false,await operationalHandoverReceiptPredicate('p'),'settle-existing'):'TRUE';
 const runtime=`${scheduledFeaturePredicate('social_purchase_actor.company_id','agent')} AND (${purchase}) AND ${project?await projectRead('settle-existing',true):'TRUE'} AND ${pms?await pmsRead('settle-existing'):'TRUE'}`;
 const actor="pending.actor_json::jsonb",now=clock,access=await sourceAccessSql('p','social_purchase_actor.assignment_id',{userId:'social_purchase_actor.user_id',now:'social_purchase_actor.now_ms'});
 const [cteHead,cteClose,featureHead]=await Promise.all([nativeInboxSqlFragment('system','social_purchase_actor_cte_head'),nativeInboxSqlFragment('system','social_purchase_actor_cte_close'),nativeInboxSqlFragment('system','social_purchase_actor_feature_head')]);
 const predicate=`EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND (${questionSource}) AND EXISTS(${cteHead}${actor}->>'userId' user_id,${actor}->>'assignmentId' assignment_id,${actor}->>'role' role,pending.company_id,${now} now_ms WHERE ${queuedSocialReplyAuthorityPredicate()}${cteClose}${featureHead}${runtime} AND ${access}))`;
 return {predicate,runtime};
}
/** Claim is its own short original Holding transaction. All source leases
 * precede its first snapshot; provider work is never part of this unit. */
export async function withWorkSocialQueueClaim(owner:SqlDatabase,input:{token:string;leaseUntil:number;now:number;postId:string|null},baseline:(database:SqlDatabase)=>Promise<Reply|null>):Promise<Reply|null>{
 const modes=await socialOwnerModes();if(![modes.work,modes.project,modes.pms].includes('enforced'))return baseline(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','The queued assistant needs its original Holding transaction.');
 const {predicate,runtime}=await queuedReplyRead(modes);
 try{return await owner.transaction(async database=>{
  await locks(database,'');
  const row=await (await nativeOwnerWriteSystemUnscoped(database,'agent_reply_claim',[input.token,input.leaseUntil,input.now,input.postId,input.postId],`agent-claim:${input.token}`,input.now,{predicate})).first<Reply>();if(!row)return null;
  const actor=JSON.parse(row.actor_json) as StaffActor,sources=await actualSources(database,actor,{key:row.id,operation:'social.agent.claim',type:'post',id:row.post_id,purpose:'settle-existing'}),source=await sourceFacts(database,actor.companyId,sources),command:Command={key:row.id,operation:'social.agent.claim',type:'post',id:row.post_id,purpose:'settle-existing'},completed=await image(database,actor,command);
  await flushFinanceDeferredEffects(database);
  if(source!==await sourceFacts(database,actor.companyId,sources)||completed!==await image(database,actor,command)||!await nativeOwnerReadFirst(database,actor.companyId,'work_social_queue_claim_guard',[row.id,input.token],undefined,{runtimePredicate:runtime}))throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original queued assistant source or authority changed during claim.');
  return row;
 });}catch(error){throw purchaseCommandFailure(error)??error;}
}

/** The original queue may finish a request without generating content when
 * its stored authority/source is no longer claimable. Failed native history
 * then supports the original requester-only explicit retry after recovery. */
export async function withWorkSocialQueueMaintenance<Result>(owner:SqlDatabase,now:number,expire:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 const modes=await socialOwnerModes();if(![modes.work,modes.project,modes.pms].includes('enforced'))return expire(owner);
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'WORK_SOCIAL_TRANSACTION_REQUIRED','Queued assistant cleanup requires its original Holding unit.');
 const {runtime}=await queuedReplyRead(modes);
 return owner.transaction(async database=>{
  await locks(database,'');const result=await expire(database);
  const picked=(await nativeOwnerReadAll<Reply>(database,'system','work_social_unclaimable_pick',[],{runtimePredicate:runtime})).results;
  const uniquePosts=[...new Map(picked.map(row=>[JSON.stringify([row.company_id,row.post_id]),row])).values()];const sources=await Promise.all(uniquePosts.map(async row=>{const actor={companyId:row.company_id},command:Command={key:row.id,operation:'social.agent.unclaimable',type:'post',id:row.post_id,purpose:'settle-existing'},native=await actualSources(database,actor,command);return {row,actor,command,native,source:await sourceFacts(database,row.company_id,native)};}));
  if(picked.length)await database.batch(await Promise.all(picked.map(row=>nativeOwnerWriteSystemUnscoped(database,'agent_unclaimable_fail',[now,row.id,row.company_id,row.actor_id,row.post_id,row.actor_json,row.attempt,row.lease_token],`agent-unclaimable:${row.id}`,now))));
  const completed=await Promise.all(sources.map(source=>image(database,source.actor,source.command)));
  await flushFinanceDeferredEffects(database);
  for(const [index,source] of sources.entries())if(source.source!==await sourceFacts(database,source.row.company_id,source.native)||completed[index]!==await image(database,source.actor,source.command))throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original unclaimable assistant source changed during native cleanup.');
  const finalized=picked.length?await nativeOwnerReadFirst<number>(database,'system','work_social_unclaimable_finalized_count',[JSON.stringify(picked)],'n',{runtimePredicate:runtime}):0;
  if(finalized!==picked.length)throw new ApiError(409,'WORK_SOCIAL_SOURCE_CHANGED','The original queued authority or no-output terminal state changed during native cleanup.');
  return result;
 });
}

/** Closed native private-file witness. It includes every actual associated
 * post (legacy malformed multi-associations cannot hide a source), and only
 * owner-selected Project/PMS/Task facts; never an input source label. */
export async function workSocialAttachmentSourceImage(database:SqlDatabase,companyId:string,type:'social_draft'|'social_post',id:string){
 const kind=type==='social_draft'?'work_social_witness_image_draft':'work_social_witness_image_post';
 const row=await nativeOwnerReadFirst<{image:string;sources:string}>(database,companyId,kind,[id,companyId,id,companyId,type,id,type,companyId,companyId]);
 if(!row)return null;return JSON.stringify([row.image,await sourceFacts(database,companyId,JSON.parse(row.sources) as Source[])]);
}
