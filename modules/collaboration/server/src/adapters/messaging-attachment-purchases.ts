import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/adapters/native-command-assertions';
import {randomUUID} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {primePurchaseBoundary,observePurchaseResults} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {financeDeferredEffectStatements} from '@erpx/finance-server/public/finance-transactions';
import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {AttachmentOperation} from '@erpx/files-server/public/attachments/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {messagingSourceReadLocks,requireMessagingPurchase,messagingOwnsAttachmentAction} from '@erpx/collaboration-server/adapters/messaging-purchases';
import {messagingRoomAccessArgs} from '@erpx/collaboration-server/adapters/messaging-source-policy';
import {nativeInboxSqlFragment} from './native-inbox-statements';
import {nativeCollaborationGuard,nativeOwnerReadFirst} from './native-owner-read';
const fileUnits=new WeakSet<SqlDatabase>();
export type MessagingAttachmentPurchase={companyId:string;targetId:string;actor:WorkContext;purpose:CapabilityPurpose;witness:string};
export async function messagingAttachmentPurchaseScope(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation?:AttachmentOperation):Promise<MessagingAttachmentPurchase|null>{
 if(type!=='messaging_room')return null;const mode=await appsPackageEnforcementMode();if(mode==='disabled')return null;if(mode==='enforced'&&operation!=='read'&&!isTransactionalSqlDatabase(database)&&!fileUnits.has(database)&&!messagingOwnsAttachmentAction(database,actor,id))throw new ApiError(503,'MESSAGING_FILE_TRANSACTION_REQUIRED','Conversation evidence requires its complete owned Files or Messages transaction.');const row=await nativeOwnerReadFirst<{id:string;company_id:string;witness:string}>(database,actor.companyId,'messaging_attachment_witness',[id,actor.companyId]);if(!row)throw new ApiError(404,'ATTACHMENT_TARGET_NOT_FOUND','The original conversation is unavailable.');return {companyId:row.company_id,targetId:row.id,actor,purpose:operation==='read'||operation==='revoke-history'?'history':operation==='withdraw'||operation==='revoke'?'settle-existing':'new-work',witness:row.witness};
}
export async function authorizeMessagingAttachmentPurchase(database:SqlDatabase,actor:WorkContext,type:string,id:string,operation:AttachmentOperation){const scope=await messagingAttachmentPurchaseScope(database,actor,type,id,operation);if(scope)await requireMessagingPurchase(database,actor,scope.purpose);}
export async function messagingAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly MessagingAttachmentPurchase[]){if(!scopes.length||await appsPackageEnforcementMode()==='disabled')return [];for(const company of [...new Set(scopes.map(scope=>scope.companyId))].sort())await messagingSourceReadLocks(database,company,true);fileUnits.add(database);return [];}
export async function messagingAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly MessagingAttachmentPurchase[]){
 const mode=await appsPackageEnforcementMode();if(!scopes.length||mode==='disabled')return;const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.targetId}:${scope.actor.userId}:${scope.purpose}`,scope])).values()],boundaries=await Promise.all(unique.map(async scope=>{const key=`message-file-purchase:${randomUUID()}`;return {key,companyId:scope.companyId,boundary:(await primePurchaseBoundary(database,mode,key,{companyId:scope.companyId,capability:'work.messages',purpose:scope.purpose}))!};}));
 const [workforceHead,workforceAnd,workforceClose]=await Promise.all([nativeInboxSqlFragment('system','workforce_actor_scope_exists_head'),nativeInboxSqlFragment('system','messaging_attachment_workforce_and'),nativeInboxSqlFragment('system','messaging_attachment_workforce_close')]);
 const guards=async (phase:string)=>(await Promise.all(unique.map(async scope=>{const actor=scope.actor,key=`message-file-${phase}:${randomUUID()}`,current=await currentAssignmentReadScope(actor,'workforce_actor_scope');return [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),nativeCollaborationGuard(database,scope.companyId,'messaging_attachment_guard',key,'messages-file-source',[scope.targetId,scope.companyId,scope.witness,...messagingRoomAccessArgs(actor),actor.companyId,actor.branchId,actor.departmentId,...current.args],{runtimePredicate:`${scheduledFeaturePredicate('message_file_source.company_id','collaboration')}${workforceAnd}${workforceHead}${current.where}${workforceClose}`}),await nativeClearCommandAssertions(database, actor.companyId, key)];}))).flat();
 return {before:[...boundaries.flatMap(item=>item.boundary.before),...await guards('before')],after:[...financeDeferredEffectStatements(database),...await guards('after'),...boundaries.flatMap(item=>item.boundary.after),...await Promise.all(boundaries.map(item=>nativeClearCommandAssertions(database, item.companyId, item.key)))],observe:mode==='shadow'?observePurchaseResults:undefined};
}
export function messagingAttachmentFailure(error:unknown){let cause=error;for(let depth=0;depth<5&&cause&&typeof cause==='object';depth++){const item=cause as {code?:string;detail?:string;cause?:unknown};if(item.code==='23514'&&(item.detail?.includes('message-file-before:')||item.detail?.includes('message-file-after:')))return new ApiError(409,'MESSAGING_ATTACHMENT_CHANGED','The original conversation, current account or purchased attachment source changed.');cause=item.cause;}return null;}
