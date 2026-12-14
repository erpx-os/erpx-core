import 'server-only';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {workSocialReadScope} from '@erpx/collaboration-server/public/work-social-read-policy';
import {sourceAccessSql} from '@erpx/collaboration-server/public/social-source-policy';
import {nativeInboxSqlFragment} from './native-inbox-statements';

/** A Task consumer repeats the included conversation source gate, including
 * generic updates whose native audience permits a linked preview. Paid Social
 * keeps its existing audience policy. The caller separately retains the
 * original Task participant/sourceAccessSql policy and owner purchase. */
async function scopeFor(database:SqlDatabase,actor:StaffActor,taskId?:string){
 const scope=await workSocialReadScope(database,actor);
 if(!scope.prefix)return {where:'TRUE',args:[] as (string|number|null)[]};
 const args=scope.args.map(value=>{if(value===null||typeof value==='string'||typeof value==='number')return value;throw new Error('WORK_TASK_SOCIAL_READ_VALUE_UNSUPPORTED');});
 const [access,originHead,featureHead,notExistsHead,guardJoin,guardWhere,guardBodyHead]=await Promise.all([sourceAccessSql('p','social_purchase_actor.assignment_id',{userId:'social_purchase_actor.user_id',now:'social_purchase_actor.now_ms'}),nativeInboxSqlFragment('system','social_task_origin_guard_head'),nativeInboxSqlFragment('system','social_purchase_actor_feature_head'),nativeInboxSqlFragment('system','social_task_origin_guard_not_exists_head'),nativeInboxSqlFragment('system','social_task_origin_guard_join'),nativeInboxSqlFragment('system','social_task_origin_guard_where'),nativeInboxSqlFragment('system','social_task_origin_guard_body_head')]);
 return {where:`${notExistsHead}${originHead}${guardJoin}${taskId===undefined?'t.company_id':'?'}${guardWhere}${taskId===undefined?'t.id':'?'}${guardBodyHead}${scope.prefix}${featureHead}${scope.where}\n AND ${access})))`,args:taskId===undefined?args:[actor.companyId,taskId,...args]};
}
/** Fixed native Task alias t. Every persisted conversation origin must still
 * pass its own included-owner or purchased Social and original audience policy
 * in the consuming native read, before its LIMIT. No caller SQL is accepted. */
export function workTaskSocialReadScope(database:SqlDatabase,actor:StaffActor){return scopeFor(database,actor);}
export function workTaskSocialReadPolicy(database:SqlDatabase,actor:StaffActor,taskId:string){return scopeFor(database,actor,taskId);}
