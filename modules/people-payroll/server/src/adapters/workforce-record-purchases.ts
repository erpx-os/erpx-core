import contract from './workforce-record-purchase-sources.json' with { type: 'json' };
import {nativePpLock,nativePpGuard} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_LEGAL_APPROVALS_SRE} from './pp-lock-tail-r68-native';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {rosterNotificationReadScope} from '@erpx/people-payroll-server/adapters/roster-notification-purchases';
import 'server-only';
import {randomUUID} from 'node:crypto';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {participantSql} from '@erpx/workflow-server/public/approval-participant-projection';
import {financialConstraintError} from '@erpx/workflow-server/public/command-guards';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {checkPurchasedCapability, readPurchasedAccess, primePurchaseBoundary, purchaseCommandFailure, runPurchaseBoundary, companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-boundary-client';
import {peoplePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {nativeCommercialCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {workforceSourceReadLocks} from '@erpx/people-payroll-server/adapters/workforce-purchases';
import type {WorkItem} from '@erpx/work-projection-ui/lib/work-item';
import type {FlowView} from '@erpx/platform-shared-ui/lib/flow';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
type Kind='time'|'leave'|'overtime';
const tables={time:'hr_time_entries',leave:'leave_requests',overtime:'overtime_requests'} as const;
type Fragment={where:string;args:(string|number|null)[]};
function render(template:string,subs:readonly (readonly [string,string])[]){
 let sql=template;
 for(const [name,value] of subs)sql=sql.split(`{${name}}`).join(value);
 return sql;
}
async function source(actor:StaffActor,kind:Kind,id:string,company:string,purchased=true){
 const leave=kind==='leave',time=kind==='time',current=await currentAssignmentReadScope(actor,'workforce_actor_scope');
 let policy:Fragment;
 if(time){
  const permissions=await Promise.all((['people.time.manage','people.compensation.read','people.compensation.payroll'] as const).map(permission=>currentAssignmentReadScope(actor,'workforce_actor_scope',permission)));
  policy={where:`(workforce_person.user_id=? OR workforce_native.submitted_by=? OR ${permissions.map(permission=>`(${permission.where})`).join(' OR ')})`,args:[actor.userId,actor.userId,...permissions.flatMap(permission=>permission.args)]};
 }else if(leave){
  const evidence=await currentAssignmentReadScope(actor,'workforce_actor_scope','leave.evidence.read');
  const [leaveParticipant, leaveCancellationParticipant] = await Promise.all([participantSql('leave','workforce_native','?','?'),participantSql('leave_cancellation','workforce_native','?','?')]);
  policy={where:`(workforce_native.created_by=? OR workforce_native.decided_by=? OR ${leaveParticipant} OR ${leaveCancellationParticipant} OR (${evidence.where}))`,args:[actor.userId,actor.userId,actor.userId,actor.assignmentId,actor.userId,actor.assignmentId,...evidence.args]};
 }else {const overtimeParticipant=await participantSql('overtime','workforce_native','?','?');policy={where:`(workforce_native.created_by=? OR ${overtimeParticipant})`,args:[actor.userId,actor.userId,actor.assignmentId]};}
 const purpose=time?`CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN 'settle-existing' ELSE 'new-work' END`:`CASE WHEN workforce_native.state IN ('draft','rejected') THEN 'new-work' ELSE 'settle-existing' END`,purchase=async(purpose:CapabilityPurpose)=>purchased?await nativeCommercialCapabilityPredicate('workforce_native.company_id','people.workforce',purpose,'workforce_source_clock.now_ms'):'TRUE';
 const canAct=time?`CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN ${await purchase('settle-existing')} ELSE ${await purchase('new-work')} END`:`CASE WHEN workforce_native.state IN ('draft','rejected') THEN ${await purchase('new-work')} ELSE ${await purchase('settle-existing')} END`;
 return {sql:render(time?contract.workforceSourceTime:leave?contract.workforceSourceLeave:contract.workforceSourceOvertime,[['canAct',canAct],['id',id],['company',company],['current',current.where],['policy',policy.where],['purchase',await purchase('history')]]),
 args:[...(time?[actor.userId,actor.userId]:[]),actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,...current.args,...policy.args],purpose,current,policy};
}
const kinds=Object.keys(tables) as Kind[];
async function queries(actor:StaffActor,selected:Kind[],id:string,company:string,purchased=true){const values=await Promise.all(selected.map(kind=>source(actor,kind,id,company,purchased)));return {sql:`${contract.workforceSourceClock} ${values.map(value=>value.sql).join(' UNION ALL ')}`,args:values.flatMap(value=>value.args)};}
function actual(id:string){return kinds.map(kind=>render(contract.workforceActual,[['table',tables[kind]],['id',id]])).join(' OR ');}
/** Exact persisted owner IDs only; unrelated People, Projects worker and
 * Learning learner foundations retain their original contracts. */
export async function workforceSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:'records'|'staff'|'inbox'){
 const mode=await peoplePackageEnforcementMode();if(mode!=='enforced'){if(mode==='shadow')await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.workforce'});return {where:'TRUE',args:[] as unknown[]};}
 const id=surface==='records'?'workspace_records.id':surface==='staff'?'staff_notifications.record_id':'e.source_id',company=surface==='records'?'workspace_records.company_id':surface==='staff'?'staff_notifications.company_id':'e.company_id';
 if(surface==='records'){const visible=await queries(actor,kinds,id,company);return {where:`(NOT(module_id='people_payroll' AND (${actual(id)})) OR EXISTS(${visible.sql}))`,args:visible.args};}
 const roster=await rosterNotificationReadScope(actor,surface);
 const type=surface==='staff'?'staff_notifications.record_type':'e.source_type',leave=await queries(actor,['leave'],id,company),overtime=await queries(actor,['overtime'],id,company),time=await queries(actor,['time'],id,company);
 return {where:`(${type} NOT IN ('leave','leave_cancellation','overtime','time_entry') OR (${type} IN ('leave','leave_cancellation') AND EXISTS(${leave.sql})) OR (${type}='overtime' AND EXISTS(${overtime.sql})) OR (${type}='time_entry' AND EXISTS(${time.sql}))) AND ${roster.where}`,args:[...leave.args,...overtime.args,...time.args,...roster.args]};
}
async function read(database:SqlDatabase,actor:StaffActor,kind:Kind,id:string,purchased=true){const src=await source(actor,kind,'workforce_input.id','workforce_input.company_id',purchased),readKind=kind==='time'?(purchased?'people_payroll_rd_workforce_record_time_purchased_frag':'people_payroll_rd_workforce_record_time_unpurchased_frag'):kind==='leave'?(purchased?'people_payroll_rd_workforce_record_leave_purchased_frag':'people_payroll_rd_workforce_record_leave_unpurchased_frag'):(purchased?'people_payroll_rd_workforce_record_overtime_purchased_frag':'people_payroll_rd_workforce_record_overtime_unpurchased_frag');return nativePeoplePayrollReadAll<{id:string;company_id:string;branch_id:string|null;department_id:string|null;state:string;can_act:boolean;image:string}>(readKind,[id,actor.companyId,...src.args],database,`${src.current.where}) AND (${src.policy.where}`).then(result=>result.results[0]??null);}
/** Repeated after generic Flow enrichment so stale flags and private sources
 * cannot be resurrected by a later shared presentation pass. */
export async function filterWorkforceWork(database:SqlDatabase,actor:WorkContext,items:WorkItem[]){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return items;if(mode==='shadow'){await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.workforce'});return items;}
 const output:WorkItem[]=[];for(const item of items){const kind=item.type==='leave'?'leave':item.type==='overtime'?'overtime':null;if(!kind){output.push(item);continue;}const source=await read(database,actor,kind,item.id);if(!source)continue;
  try{const current=kind==='leave'?await(await import("@erpx/people-payroll-server/public/leave-read")).getLeave(actor.holdingId,item.id,actor,database):await(await import("@erpx/people-payroll-server/public/overtime-read")).getOvertime(actor,item.id,database),actions=current.permittedActions.filter(action=>!['cancel','withdraw'].includes(action)),access=current.purchase??await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'people.workforce'}),allowed=actions.some(action=>['save','submit'].includes(action)?access.newWork:access.settleExisting),canAct=item.canAct&&allowed;
   output.push({...item,canAct,...(!canAct?{queue:item.queue==='completed'?'completed':'waiting',actionKind:'work',relationships:(item.relationships??[]).filter(value=>!['assigned','approval'].includes(value)),flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined}:{})});
  }catch(error){if(error instanceof ApiError&&[403,404].includes(error.status))continue;throw error;}
 }return output;
}
export async function requireWorkforceFlowHistory(database:SqlDatabase,actor:StaffActor,id:string){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return;
 if(!await read(database,actor,'leave',id,false))throw new ApiError(404,'WORKFORCE_SOURCE_NOT_FOUND','The original Leave source is unavailable in the current role.');
 await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:'people.workforce',purpose:'history'});
}
export async function workforceDocumentFlow(database:SqlDatabase,actor:StaffActor,view:FlowView){if(await peoplePackageEnforcementMode()!=='enforced')return view;const source=await read(database,actor,'leave',view.recordId);if(!source)throw new ApiError(404,'WORKFORCE_SOURCE_NOT_FOUND','The original Leave source is unavailable in the current role.');return source.can_act?view:{...view,canAct:false,canManage:false};}
function workforceFlowSourceKind(actor:StaffActor){
 if(hasPermission(actor,'leave.evidence.read'))return actor.authority?actor.iam?.hrAppointmentVersion!==undefined?'pp_guard_workforce_flow_source_evidence_auth_hr':'pp_guard_workforce_flow_source_evidence_auth_nohr':actor.iam?.hrAppointmentVersion!==undefined?'pp_guard_workforce_flow_source_evidence_noauth_hr':'pp_guard_workforce_flow_source_evidence_noauth_nohr';
 return actor.authority?actor.iam?.hrAppointmentVersion!==undefined?'pp_guard_workforce_flow_source_noevidence_auth_hr':'pp_guard_workforce_flow_source_noevidence_auth_nohr':actor.iam?.hrAppointmentVersion!==undefined?'pp_guard_workforce_flow_source_noevidence_noauth_hr':'pp_guard_workforce_flow_source_noevidence_noauth_nohr';
}
/** Only the original direct Flow-assignment pool owns this transaction. The
 * actual retained Leave source and current authority repeat after all effects. */
export async function withWorkforceFlowAssignment<Result>(owner:SqlDatabase,actor:StaffActor,id:string,command:{key:string;stepKey:string;saveDefault:boolean},run:(database:SqlDatabase)=>Promise<Result>){
 const mode=await peoplePackageEnforcementMode();if(mode==='disabled')return run(owner);if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'WORKFORCE_TRANSACTION_REQUIRED','Leave routing requires its original Holding transaction.');
 try{return await owner.transaction(async database=>{
  const locks=companyPurchaseReadLocks(database,actor.companyId);await database.batch([locks[0],...workforceSourceReadLocks(database),nativePpLock(PP_LOCK_LEGAL_APPROVALS_SRE,[]).withContext({db:database}),...locks.slice(1)]);
  const before=await read(database,actor,'leave',id,false);if(!before)throw new ApiError(404,'WORKFORCE_SOURCE_NOT_FOUND','The original Leave source is unavailable in the current role.');
  const replay=await nativePeoplePayrollReadAll<Record<string,unknown>>('people_payroll_rd_workforce_flow_assign_receipt',[command.key,id,actor.userId,actor.companyId],database).then(result=>result.results[0]),purpose=replay?'history' as const:command.saveDefault||['draft','rejected'].includes(before.state)||command.stepKey==='draft'?'new-work' as const:'settle-existing' as const,scope={companyId:actor.companyId,capability:'people.workforce',purpose},key=`workforce-flow:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,key,scope))!;
  await checkPurchasedCapability(database,mode,scope);await runPurchaseBoundary(database, boundary.before);const result=await run(database);await flushFinanceDeferredEffects(database);
  const after=await read(database,actor,'leave',id,false);if(!after||after.image!==before.image)throw new ApiError(409,'WORKFORCE_SOURCE_CHANGED','The actual Leave source or current role changed before routing committed.');
   const final=await queries(actor,['leave'],'workforce_input.id','workforce_input.company_id',false);const observations=await executeWithNativeEffects(database,[...boundary.after,nativePpGuard(workforceFlowSourceKind(actor),key,'workforce-flow-source',[id,actor.companyId,...final.args,before.image]),clearWorkflowCommandAssertions(database, key)],{db:database,companyId:actor.companyId,key,now:Date.now()});boundary.observe?.(observations);return result;
 });}catch(error){throw purchaseCommandFailure(error)??financialConstraintError(error)??error;}
}

/** Exact native record policy for a Server-side product role candidate. This
 * does not depend on the rollout switch and never supplies a WorkContext. */
export async function hasWorkforceProductRecordHistory(database:SqlDatabase,actor:StaffActor,kind:'leave'|'overtime',id:string){return !!await read(database,actor,kind,id,true);}
