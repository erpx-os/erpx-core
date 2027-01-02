import 'server-only';

import { createHash } from 'node:crypto';
import type {SqlDatabase,SqlValue} from '@erpx/platform-runtime-server/public/runtime/types';

import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {nativeOperationsReadSql} from '@erpx/operations-server/public/native-operations-read';
import { socialProjectAudienceReadPredicate } from '@erpx/projects-server/public/collaboration-home-sources';
import { socialPmsSourceFacts } from '@erpx/pms-server/public/social-source-facts';
import { pmsSocialSourcePurchasePredicate } from '@erpx/pms-server/public/social-source-purchases';

import { scheduledFeaturePredicate } from "@erpx/pms-server/public/feature-availability";
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';

import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode, projectsPackageEnforcementMode, pmsPackageEnforcementMode} from '@erpx/commercial-server/public/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {packageClockSql,nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {workSocialNativePostPredicate,workSocialUnresolvedPostPredicate,operationalHandoverReceiptPredicate,operationalHandoverBindings} from '@erpx/collaboration-server/adapters/work-social-source';

import{units}from '@erpx/collaboration-server/adapters/work-social-unit-state';
import {nativeOwnerReadAll,nativeOwnerReadFirst} from './native-owner-read';
import {nativeInboxSqlFragment} from './native-inbox-statements';
type Reader=Pick<StaffActor,'companyId'|'userId'>&Partial<StaffActor>;
type ReadScope={prefix:string;where:string;args:SqlValue[];prefixKey:string;whereKey:string};
export const actorKey=(actor:StaffActor)=>JSON.stringify([actor.companyId,actor.branchId,actor.departmentId,actor.userId,actor.assignmentId,actor.role,actor.authority??null,actor.iam??null]);
export const clock=packageClockSql;
function selected(actor:Reader):actor is StaffActor{return typeof actor.assignmentId==='string'&&typeof actor.role==='string'&&'branchId' in actor&&'departmentId' in actor;}
export function purchaseKeyOf(actor:Reader,args:readonly unknown[],handover=false){if(selected(actor)){return `pa:selected:${args.length}:${actor.authority?1:0}:${actor.iam?.hrAppointmentVersion!==undefined?1:0}:${handover?1:0}`;}return `pa:unselected:${args.length}`;}
export async function actorScope(actor:Reader){
 const [cteHead,cteClose,workforceHead,nowWhere,unselectedHead]=await Promise.all([nativeInboxSqlFragment('system','social_purchase_actor_cte_head'),nativeInboxSqlFragment('system','social_purchase_actor_cte_close'),nativeInboxSqlFragment('system','workforce_actor_scope_exists_head'),nativeInboxSqlFragment('system','social_purchase_actor_cte_now_where'),nativeInboxSqlFragment('system','social_purchase_actor_cte_unselected_head')]);
 if(selected(actor)){const current=await currentAssignmentReadScope(actor,'workforce_actor_scope');const args=[actor.userId,actor.assignmentId,actor.role,actor.companyId,actor.companyId,actor.branchId,actor.departmentId,...current.args] as SqlValue[];return {prefix:`${cteHead}?::text user_id,?::text assignment_id,?::text role,?::text company_id,${clock}${nowWhere}${workforceHead}${current.where})${cteClose}`,args,prefixKey:purchaseKeyOf(actor,args)};}
 // Recipient visibility probes keep their original existential current account
 // policy. No replacement acting role or queued authority is selected here.
 return {prefix:`${cteHead}g.user_id,g.id assignment_id,g.role,g.company_id,${clock}${unselectedHead}${clock}) AND iam_principal_active(g.user_id,g.company_id,${clock})${cteClose}`,args:[actor.userId,actor.companyId,actor.assignmentId??null,actor.assignmentId??null] as SqlValue[],prefixKey:purchaseKeyOf(actor,[actor.userId,actor.companyId,actor.assignmentId??null,actor.assignmentId??null])};
}
/** Byte-identical source-rows absence guard for the PMS
 * read-policy call site in this adapter. Only the trailing tail
 * varies; the source-rows head, bind order and lock semantics stay unchanged.
 * The project-purchase source-absence sites keep their own helper untouched. */
const sourceRowsAbsentGuard=async(tail:string)=>{const [absentHead,sourceRows,absentMid]=await Promise.all([nativeInboxSqlFragment('system','social_post_source_absent_head'),nativeInboxSqlFragment('system','social_post_source_rows'),nativeInboxSqlFragment('system','social_post_source_absent_mid')]);return `${absentHead}${sourceRows}${absentMid}${tail})`;};
export async function projectRead(purpose:CapabilityPurpose,enforced:boolean){const [sources,policy]=await Promise.all([nativeOperationsReadSql('operations_rd_project_social_purchase_sources'),nativeOperationsReadSql('operations_rd_project_social_source_read_policy')]);const [absentHead,absentJoin,absentTail,sourceRows,absentWrapHead]=await Promise.all([nativeInboxSqlFragment('system','project_purchase_source_absent_head'),nativeInboxSqlFragment('system','project_purchase_source_absent_join'),nativeInboxSqlFragment('system','project_purchase_source_absent_tail'),nativeInboxSqlFragment('system','social_post_source_rows'),nativeInboxSqlFragment('system','project_purchase_source_absent_wrap_head')]);const absent=(predicate:string)=>`${absentHead}${sourceRows}${absentJoin}${sources.sql}${absentTail}${predicate})`;return `${absentWrapHead}${absent(`${policy.sql} AND ${enforced?`${await scheduledFeaturePredicate('p.company_id','projects')} AND (source.kind<>'staff_task' OR ${await scheduledFeaturePredicate('p.company_id','operations')}) AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read') AND ${await nativeCommercialCapabilityPredicate('p.company_id','projects.wbs',purpose,'social_purchase_actor.now_ms')} AND (source.kind<>'staff_task' OR ${await nativeCommercialCapabilityPredicate('p.company_id','projects.tasks',purpose,'social_purchase_actor.now_ms')})`:'TRUE'}`)}) AND ${enforced?(await socialProjectAudienceReadPredicate()):'TRUE'}`;}
async function operationalRead(purpose:CapabilityPurpose){
 const kind=purpose==='history'?'operations_rd_work_social_operational_read_history':purpose==='new-work'?'operations_rd_work_social_operational_read_new_work':'operations_rd_work_social_operational_read_settle_existing';
 return (await nativeOperationsReadSql(kind)).sql;
}
export async function purchasedReadWhere(project:boolean,stories:boolean,typed?:string,purpose:CapabilityPurpose='history'){
 typed??=await operationalHandoverReceiptPredicate('p');
 const purchased=await nativeCommercialCapabilityPredicate(stories?'social_stories.company_id':'p.company_id','work.social',purpose,'social_purchase_actor.now_ms');
 const existsHead=await nativeInboxSqlFragment('system','social_purchase_actor_exists_head');
 return `${existsHead}${await scheduledFeaturePredicate('social_purchase_actor.company_id','collaboration')} AND ${stories?purchased:`CASE WHEN ${typed} THEN ${await operationalRead(purpose)} AND ${await projectRead(purpose,project)} ELSE (${purchased} OR NOT (${await workSocialNativePostPredicate('p')}) AND NOT (${await workSocialUnresolvedPostPredicate()}) AND ${await projectRead(purpose,project)}) END`})`;
}
const projectOnlyReadWhere=async(purpose:CapabilityPurpose='history')=>{const existsHead=await nativeInboxSqlFragment('system','social_purchase_actor_exists_head');return `${existsHead}${await projectRead(purpose,true)})`;};
export async function pmsRead(purpose:CapabilityPurpose){const [existsHead,pmsReadTailHead,pmsReadTailMid]=await Promise.all([nativeInboxSqlFragment('system','social_purchase_actor_exists_head'),nativeInboxSqlFragment('system','social_pms_read_tail_head'),nativeInboxSqlFragment('system','social_pms_read_tail_mid')]);return `${existsHead}${await sourceRowsAbsentGuard(`${pmsReadTailHead}${socialPmsSourceFacts}${pmsReadTailMid}${await pmsSocialSourcePurchasePredicate(purpose)})`)}`;}
export async function socialOwnerModes(){const [work,project,pms]=await Promise.all([appsPackageEnforcementMode(),projectsPackageEnforcementMode(),pmsPackageEnforcementMode()]);return {work,project,pms,disabled:work==='disabled'&&project==='disabled'&&pms==='disabled'};}
export function workSocialReadScope(database:SqlDatabase,actor:Reader,stories=false):Promise<ReadScope>{return socialReadScope(database,actor,stories);}
async function socialReadScope(database:SqlDatabase,actor:Reader,stories=false,strict=false):Promise<ReadScope>{
 const {work:mode,project,pms}=strict?{work:'enforced' as const,project:'enforced' as const,pms:'enforced' as const}:await socialOwnerModes();if(mode==='shadow')await readPurchasedAccesses(database,mode,actor.companyId,['work.social']);if(mode!=='enforced'){if(stories||project!=='enforced'&&pms!=='enforced')return {prefix:'',where:'TRUE',args:[],prefixKey:'pa:open:0',whereKey:'ws:open'};const scope=await actorScope(actor);return {...scope,whereKey:`ws:${mode}:${project}:${pms}:history:${stories?1:0}:0`,where:[project==='enforced'?await projectOnlyReadWhere():'TRUE',pms==='enforced'?await pmsRead('history'):'TRUE'].join(' AND ')};}
 const scope=await actorScope(actor),handover=units.get(database)?.handover;
 let typed=await operationalHandoverReceiptPredicate('p');if(handover){const [handoverCte,handoverExistsHead]=await Promise.all([nativeInboxSqlFragment('system','social_operational_handover_cte'),nativeInboxSqlFragment('system','social_operational_handover_exists_head')]);scope.prefix=scope.prefix.trimEnd()+handoverCte;scope.args.push(handover.id,JSON.stringify(handover.sources));typed='('+typed+handoverExistsHead+await operationalHandoverBindings('p')+'=temporary.sources))';}
 // Paid Social keeps the original audience/linked-preview policy. Included
 // Project/PMS text additionally needs its actual source owner; it cannot
 // become free general Social merely by naming a business record.
 return {...scope,prefixKey:purchaseKeyOf(actor,scope.args,Boolean(handover)),whereKey:`ws:enforced:${project}:${pms}:history:${stories?1:0}:${handover?1:0}`,where:`(${await purchasedReadWhere(project==='enforced',stories,typed)}) AND ${!stories&&project==='enforced'?await projectOnlyReadWhere():'TRUE'} AND ${!stories&&pms==='enforced'?await pmsRead('history'):'TRUE'}`};
}
export async function workSocialPresentation(database:SqlDatabase,actor:StaffActor,ids:readonly string[]=[]){
 const {work:mode,project,pms}=await socialOwnerModes();
 const context=createHash('sha256').update(actorKey(actor)).digest('hex');
 if(mode!=='enforced'&&project!=='enforced'&&pms!=='enforced')return {context,purchase:undefined,posts:undefined};
 const accesses=await readPurchasedAccesses(database,mode,actor.companyId,['work.social','work.actions']);
 const actualRevision=mode==='disabled'?(await readPurchasedAccesses(database,'enforced',actor.companyId,['pms.front-desk']))['pms.front-desk'].revision:accesses['work.social'].revision;
 const scope=await actorScope(actor),revision=createHash('sha256').update(JSON.stringify([actualRevision,context])).digest('hex');
 const featureExistsHead=await nativeInboxSqlFragment('system','social_purchase_actor_exists_head');
 const base=mode==='enforced'?`${featureExistsHead}${await scheduledFeaturePredicate('social_purchase_actor.company_id','collaboration')})`:'TRUE';
 const taskReady=Boolean(await nativeOwnerReadFirst(database,actor.companyId,'work_social_presentation_task_ready',[...scope.args],undefined,{ctePrefix:scope.prefixKey}));
 const active=Boolean(await nativeOwnerReadFirst(database,actor.companyId,'work_social_presentation_active',[...scope.args],undefined,{ctePrefix:scope.prefixKey,runtimePredicate:`active:${mode==='enforced'?1:0}`}));
 const minimal=(value:typeof accesses[string])=>({newWork:active&&value.newWork,settleExisting:active&&value.settleExisting,history:active&&value.history,revision});
 const purchase=mode==='enforced'?minimal(accesses['work.social']):undefined;
 if(!ids.length)return {context,purchase,posts:undefined};
 const enforcedProjectRead=async(purpose:CapabilityPurpose)=>project==='enforced'?await projectOnlyReadWhere(purpose):'TRUE';
 const [existsHead,absentHead,absentJoin,absentTail,sourceRows,absentWrapHead]=await Promise.all([nativeInboxSqlFragment('system','social_purchase_actor_exists_head'),nativeInboxSqlFragment('system','project_purchase_source_absent_head'),nativeInboxSqlFragment('system','project_purchase_source_absent_join'),nativeInboxSqlFragment('system','project_purchase_source_absent_tail'),nativeInboxSqlFragment('system','social_post_source_rows'),nativeInboxSqlFragment('system','project_purchase_source_absent_wrap_head')]);
 const absentHandover=async(predicate:string)=>`${absentHead}${sourceRows}${absentJoin}${(await nativeOperationsReadSql('operations_rd_project_social_purchase_sources')).sql}${absentTail}${predicate})`;
 const ownerDecision=async(purpose:CapabilityPurpose)=>mode==='enforced'?`(${await purchasedReadWhere(project==='enforced',false,await operationalHandoverReceiptPredicate('p'),purpose)}) AND ${existsHead}NOT (${await operationalHandoverReceiptPredicate('p')}) OR ${project!=='enforced'?'TRUE':`${absentWrapHead}${await absentHandover(await nativeCommercialCapabilityPredicate('p.company_id','projects.handover',purpose,'social_purchase_actor.now_ms'))})`})`:await enforcedProjectRead(purpose);
 const decision=async(purpose:CapabilityPurpose)=>`(${await ownerDecision(purpose)}) AND ${await enforcedProjectRead(purpose)} AND ${pms==='enforced'?await pmsRead(purpose):'TRUE'}`;
 // One read per purpose: the composite runtimePredicate (three decision
 // expansions) exceeds the native notification-statement body bound
 // (32KB, measured ~76KB for the predicate alone). Each split read carries
 // the identical scope args/ids/now binds inside the same caller tx, and
 // rows merge by post id — the Rust template and fence are unchanged.
 const decisionNow=Date.now();
 const decisionValues=[...scope.args,JSON.stringify(ids),actor.companyId,actor.userId,decisionNow,decisionNow,actor.assignmentId];
 const readPurpose=async(purpose:CapabilityPurpose,alias:'new_work'|'settle_existing'|'history')=>{
  const rows=(await nativeOwnerReadAll<{id:string;[alias:string]:unknown}>(database,actor.companyId,'work_social_presentation_decisions',decisionValues,{ctePrefix:scope.prefixKey,runtimePredicate:`dec:${purpose}:${alias}:${mode}:${project}:${pms}`})).results;
  return new Map(rows.map(row=>[row.id,row[alias]===true]));
 };
 const newWorkById=await readPurpose('new-work','new_work'),settleExistingById=await readPurpose('settle-existing','settle_existing'),historyById=await readPurpose('history','history');
 const rows=[...new Set([...newWorkById.keys(),...settleExistingById.keys(),...historyById.keys()])].map(id=>({id,new_work:newWorkById.get(id)??false,settle_existing:settleExistingById.get(id)??false,history:historyById.get(id)??false}));
 return {context,purchase,posts:Object.fromEntries(rows.map(row=>[row.id,{newWork:row.new_work,settleExisting:row.settle_existing,history:row.history,revision,createTask:row.new_work&&taskReady&&accesses['work.actions'].newWork}]))};
}
export async function requireWorkSocialRead(database:SqlDatabase,actor:Reader,id:string){
 const scope=await workSocialReadScope(database,actor);if(!scope.prefix)return;
 if(!await nativeOwnerReadFirst(database,actor.companyId,'work_social_require_read',[...scope.args,id,actor.companyId],undefined,{ctePrefix:scope.prefixKey,runtimePredicate:scope.whereKey}))throw new ApiError(404,'POST_NOT_FOUND','This post is unavailable.');
}
