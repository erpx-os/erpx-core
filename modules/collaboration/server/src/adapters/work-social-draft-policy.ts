import { actorScope, socialOwnerModes, requireWorkSocialRead } from '@erpx/collaboration-server/adapters/work-social-read-policy';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/adapters/native-command-assertions';
import { units } from '@erpx/collaboration-server/adapters/work-social-unit-state';
import 'server-only';

import { randomUUID } from 'node:crypto';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';

import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import { pmsSocialSourcePurchaseScopes } from '@erpx/pms-server/public/social-source-purchases';

import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";

import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';

import {readPurchasedAccesses, checkPurchasedCapability} from '@erpx/commercial-server/public/purchase-command-boundary';
import {appsPackageEnforcementMode, projectsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';

export type Source={kind:'staff_task'|'staff_project'|'pms_record';id:string};
export type Command={key:string;operation:string;purpose:CapabilityPurpose;type:'post'|'draft'|'story';id?:string;sources?:Source[];audienceProjectId?:string|null;publishedDraftReplay?:boolean;privateImages?:true;providerSources?:true};
/** Run guard effects in order on the caller's unit (mirrors the proven
 *  native-command-commit flush): lazy/marker descriptors execute via run()
 *  with the caller database, real prepared statements batch on it — a
 *  statement bound elsewhere still fails closed in batch. */
async function runCurrentGuards(database:SqlDatabase,actor:StaffActor,key:string,effects:readonly unknown[]){
 const pending:unknown[]=[];
 const flush=async()=>{if(pending.length)await database.batch(pending.splice(0) as never);};
 for(const item of effects){
  const effect=(item&&typeof (item as {then?:unknown}).then==='function'?await item:item) as {sql?:unknown;__nativeWrite?:boolean;__nativeGuard?:boolean;withContext?:(context:{companyId:string;db:SqlDatabase;key:string;now:number})=>{run():Promise<unknown>};run?:()=>Promise<unknown>}|null;
  if(!effect)continue;
  if((effect.__nativeWrite===true||effect.__nativeGuard===true)&&typeof effect.withContext==='function'){await flush();await effect.withContext({companyId:actor.companyId,db:database,key,now:Date.now()}).run();continue;}
  if(typeof effect.run==='function'&&typeof effect.sql!=='string'){await flush();await effect.run();continue;}
  pending.push(effect);
 }
 await flush();
}
export async function current(database:SqlDatabase,actor:StaffActor,key:string){const scope=await actorScope(actor);if(!await nativeOwnerReadFirst(database,actor.companyId,'work_social_draft_policy_current',[...scope.args],undefined,{ctePrefix:scope.prefix,runtimePredicate:scheduledFeaturePredicate('company_id','collaboration')}))throw new ApiError(403,'WORK_SOCIAL_AUTHORITY_CHANGED','The original current Social account or role changed.');await runCurrentGuards(database,actor,key,[...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)]);}
export async function actualSources(database:SqlDatabase,actor:Pick<StaffActor,'companyId'>,command:Command):Promise<Source[]>{
 const rows:Source[]=[];if(command.id&&command.type==='post')rows.push(...(await nativeOwnerReadAll<Source>(database,actor.companyId,'work_social_source_rows',[command.id,actor.companyId])).results);
 if(command.id&&command.type==='draft'){const draft=await nativeOwnerReadFirst<{sources_json:string;post_id:string|null}>(database,actor.companyId,'work_social_draft_sources',[command.id,actor.companyId]);if(draft){rows.push(...JSON.parse(draft.sources_json) as Source[]);if(draft.post_id)rows.push(...(await nativeOwnerReadAll<Source>(database,actor.companyId,'work_social_source_rows',[draft.post_id,actor.companyId])).results);}}
 rows.push(...command.sources??[]);return [...new Map(rows.map(row=>[`${row.kind}:${row.id}`,row])).values()];
}
export async function capabilities(database:SqlDatabase,actor:StaffActor,command:Command,sources:Source[],purpose:CapabilityPurpose){
 const rows=(await nativeOwnerReadAll<{kind:string;id:string;project_id:string|null;pms:boolean;task_id:string|null;template_id:string|null}>(database,actor.companyId,'work_social_capability_sources',[JSON.stringify(sources),actor.companyId,actor.companyId,actor.companyId])).results;
 const handover=units.get(database)?.handover,typedUnit=handover&&(command.operation==='work.handover.publish'&&command.key===`${handover.key}-operations`||command.operation==='social.draft.save'&&command.key===handover.key&&command.id===`post-draft-${handover.key}`||command.operation==='social.post.publish'&&command.key===`${handover.key}-publish`&&command.id===`post-draft-${handover.key}`),typedPost=command.type==='post'&&command.id?await nativeOwnerReadFirst(database,actor.companyId,'work_social_typed_handover_post',[command.id,actor.companyId]):null;
 const codes=new Set<string>(),project=await projectsPackageEnforcementMode(),social=(await readPurchasedAccesses(database,await appsPackageEnforcementMode(),actor.companyId,['work.social']))['work.social'],socialAllowed=purpose==='new-work'?social.newWork:purpose==='settle-existing'?social.settleExisting:social.history;
 if(typedUnit||typedPost){for(const row of rows){if(row.kind==='staff_task'&&row.task_id&&!row.project_id){codes.add('work.actions');if(row.template_id)codes.add('work.advanced-routines');}else if(row.project_id&&project==='enforced'){codes.add('projects.wbs');codes.add('projects.handover');if(row.kind==='staff_task')codes.add('projects.tasks');}else if(!row.pms&&!row.project_id)codes.add('work.social');}return [...codes];}
 if(socialAllowed||!rows.length||rows.some(row=>!row.project_id&&!row.pms))codes.add('work.social');
 // System posts are original owner projections rather than human freeform.
 if(command.type==='post'&&command.id&&await nativeOwnerReadFirst(database,actor.companyId,'work_social_system_post',[command.id,actor.companyId]))codes.delete('work.social');
 for(const row of rows)if(row.project_id&&project==='enforced'){codes.add('projects.wbs');if(row.kind==='staff_task')codes.add('projects.tasks');}
 return [...codes];
}
export async function requireWorkSocialDraftRead(database:SqlDatabase,actor:StaffActor,id:string,edit=false){
 const {work:mode,project,disabled}=await socialOwnerModes();if(disabled)return;const row=await nativeOwnerReadFirst<{comment_parent_post_id:string|null;edit_post_id:string|null;published_post_id:string|null}>(database,actor.companyId,'work_social_draft_target',[id,actor.companyId]);if(!row)throw new ApiError(404,'DRAFT_NOT_FOUND','Draft unavailable.');
 const command:Command={key:'read',operation:'read',type:'draft',id,purpose:edit?row.comment_parent_post_id?'settle-existing':'new-work':'history'},sources=await actualSources(database,actor,command);await current(database,actor,`work-social-draft:${randomUUID()}`);for(const capability of await capabilities(database,actor,command,sources,command.purpose))await checkPurchasedCapability(database,capability.startsWith('projects.')?project:mode,{companyId:actor.companyId,capability,purpose:command.purpose});await pmsSocialSourcePurchaseScopes(database,actor,sources.filter(source=>source.kind==='pms_record').map(source=>source.id),command.purpose);const post=row.comment_parent_post_id??row.edit_post_id??row.published_post_id;if(post)await requireWorkSocialRead(database,actor,post);
}
