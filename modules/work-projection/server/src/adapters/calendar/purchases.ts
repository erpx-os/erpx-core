import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import 'server-only';
import { nativeClearCommandAssertions } from '@erpx/collaboration-server/public/native/native-command-assertions';
import {randomUUID} from 'node:crypto';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import type {CalendarPurchaseControls} from '@erpx/work-projection-ui/lib/calendar-purchases';
import type {CalendarCommand,CalendarItem} from '@erpx/work-projection-server/public/rules/calendar-domain';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {iamMutationGuards} from '@erpx/identity-access-server/public/iam-store';
import {lockQueuedCommandAuthority,requireQueuedAccountAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {companyPurchaseReadLocks, readPurchasedAccess, checkPurchasedCapability, primePurchaseBoundary, purchaseCommandFailure, runPurchaseBoundary} from '@erpx/commercial-server/public/purchase-boundary-client';
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {CapabilityPurpose} from '@erpx/commercial-server/public/rules/packages';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {lockScheduledFeatureSources} from '@erpx/pms-server/public/scheduled-feature-source-locks';
import {isTransactionalSqlDatabase,type SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {captureCalendarReminderAuthority} from './reminder-authority';
import {nativeWorkFirst,nativeWorkLock,WP_RD_CALENDAR_ACTOR_SCOPE,WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT,WP_RD_CALENDAR_MANUAL_RELEASE,WP_LOCK_CALENDAR_MANUAL_SOURCES,WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY,WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE,WP_RD_CALENDAR_ANNOUNCEMENT_VERSION,WP_RD_CALENDAR_APPOINTMENT_AUTHORITY,WP_RD_CALENDAR_APPOINTMENT_EXISTS,WP_RD_CALENDAR_APPOINTMENT_IMAGE,WP_RD_CALENDAR_APPOINTMENT_VERSION,WP_RD_CALENDAR_COMMAND_RECEIPT,WP_RD_CALENDAR_INVITED_ATTENDEE,WP_RD_CALENDAR_ORGANIZER_PERSON,WP_RD_CALENDAR_ROLE_MANAGE,WP_RD_CALENDAR_ROLE_PUBLISH} from '../native-work-plan';

export const isManualCalendarCommand=(input:CalendarCommand)=>input.action.startsWith('appointment.')||input.action.startsWith('announcement.');
function calendarCommandPurpose(input:CalendarCommand):CapabilityPurpose{
 if(input.action==='appointment.save'||input.action==='announcement.save'||input.action==='announcement.status'&&input.status==='published'||input.action==='appointment.reminder.set'&&input.minutes!==null)return 'new-work';
 return 'settle-existing';
}
async function current(database:SqlDatabase,actor:WorkContext,key:string,guards=false){
 const scope=await currentAssignmentReadScope(actor,'workforce_actor_scope');
 if(!await nativeWorkFirst(actor.authority?WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT:WP_RD_CALENDAR_ACTOR_SCOPE,[actor.companyId,actor.branchId,actor.departmentId,...scope.args],database,actor.companyId))throw new ApiError(403,'CALENDAR_AUTHORITY_CHANGED','Choose a current Calendar account, Company and role.');
 if(guards)await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),await nativeClearCommandAssertions(database, actor.companyId, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
async function ready(database:SqlDatabase,actor:WorkContext){
 if(!await nativeWorkFirst<boolean>(WP_RD_CALENDAR_MANUAL_RELEASE,[actor.companyId],database,actor.companyId,'allowed'))throw new ApiError(403,'FEATURE_COMING_SOON','Manual Work Calendar is not released for this Company.');
}
export async function calendarPurchaseControls(database:SqlDatabase,actor:WorkContext):Promise<CalendarPurchaseControls|undefined>{
 const mode=await appsPackageEnforcementMode();if(mode==='disabled')return;
 await current(database,actor,`calendar-read:${randomUUID()}`);
 const access=await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:'work.calendar'});
 const released=!!await nativeWorkFirst<boolean>(WP_RD_CALENDAR_MANUAL_RELEASE,[actor.companyId],database,actor.companyId,'allowed');
 return {newWork:released&&access.newWork,settleExisting:released&&access.settleExisting,history:released&&access.history,revision:access.revision};
}
export async function requireCalendarCurrentActor(database:SqlDatabase,actor:WorkContext){if(await appsPackageEnforcementMode()!=='disabled')await current(database,actor,`calendar-current:${randomUUID()}`);}
export function calendarPurchasedItems(items:CalendarItem[],access:CalendarPurchaseControls|undefined){
 if(!access)return items;if(!access.history)return [];
 return items.map(item=>({...item,permittedActions:item.permittedActions.filter(action=>['appointment.save','announcement.save','announcement.published'].includes(action)?access.newWork:access.settleExisting)}));
}
function kind(input:Pick<CalendarCommand,'action'>){return input.action.startsWith('appointment.')?'appointment':'announcement';}
async function image(database:SqlDatabase,companyId:string,type:string,id:string){
 const kind=type==='announcement'?WP_RD_CALENDAR_ANNOUNCEMENT_IMAGE:WP_RD_CALENDAR_APPOINTMENT_IMAGE;
 return nativeWorkFirst<string>(kind,[id,companyId],database,companyId,'image');
}
async function recordAuthority(database:SqlDatabase,actor:WorkContext,input:Pick<CalendarCommand,'action'>,id:string,existing:boolean){
 const type=kind(input),row=await nativeWorkFirst<{company_id:string;branch_id:string|null;department_id:string|null;created_by:string;organizer_person_id?:string|null}>(type==='appointment'?WP_RD_CALENDAR_APPOINTMENT_AUTHORITY:WP_RD_CALENDAR_ANNOUNCEMENT_AUTHORITY,[id,actor.companyId],database,actor.companyId);
 if(!row){if(existing)throw new ApiError(404,'NOT_FOUND','The original Calendar record is unavailable.');return;}
 const placement=await currentAssignmentReadScope(actor,'workforce_actor_scope');
 if(!await nativeWorkFirst(actor.authority?WP_RD_CALENDAR_ACTOR_SCOPE_CONTEXT:WP_RD_CALENDAR_ACTOR_SCOPE,[row.company_id,row.branch_id,row.department_id,...placement.args],database,actor.companyId))throw new ApiError(403,'CALENDAR_SOURCE_CHANGED','The original Calendar workspace is outside the selected role.');
 if(type==='announcement'){
  if(!hasPermission(actor,'calendar.announcements.publish')||!await nativeWorkFirst<boolean>(WP_RD_CALENDAR_ROLE_PUBLISH,[actor.role,actor.companyId],database,actor.companyId,'allowed'))throw new ApiError(403,'PERMISSION_REQUIRED','The current role cannot publish or manage Calendar announcements.');return;
 }
 if(input.action==='appointment.respond'||input.action==='appointment.reminder.set'){
  if(!await nativeWorkFirst(WP_RD_CALENDAR_INVITED_ATTENDEE,[id,actor.companyId,actor.userId],database,actor.companyId))throw new ApiError(403,'INVITATION_UNAVAILABLE','The original Calendar invitation is unavailable.');return;
 }
 const own=row.created_by===actor.userId||!!await nativeWorkFirst(WP_RD_CALENDAR_ORGANIZER_PERSON,[row.organizer_person_id??null,actor.companyId,actor.userId],database,actor.companyId);
 if(!own&&(!hasPermission(actor,'calendar.appointments.manage')||!await nativeWorkFirst<boolean>(WP_RD_CALENDAR_ROLE_MANAGE,[actor.role,actor.companyId],database,actor.companyId,'allowed')))throw new ApiError(403,'PERMISSION_REQUIRED','The current role cannot manage this original Calendar appointment.');
}
export async function calendarManualSourceReadLocks(database:SqlDatabase,companyId:string){
 const locks=companyPurchaseReadLocks(database,companyId),manual=await nativeWorkLock(WP_LOCK_CALENDAR_MANUAL_SOURCES,[],database,companyId);
 await database.batch([locks[0],...manual]);
 await lockQueuedCommandAuthority(database);await lockScheduledFeatureSources(database);await database.batch(locks.slice(1));
}
export async function requireCalendarReminderRecordAuthority(database:SqlDatabase,actor:WorkContext,id:string,self:boolean){
 await recordAuthority(database,actor,{action:self?'appointment.reminder.set':'appointment.reschedule'},id,true);
 await ready(database,actor);
}
/** Only the normal manual Calendar transaction enters this boundary. Roster
 * and People preparation retain their existing named original owner units. */
export async function withCalendarPurchasedTransaction<Result>(owner:SqlDatabase,actor:WorkContext,input:CalendarCommand,key:string,run:(database:SqlDatabase)=>Promise<Result>):Promise<Result>{
 if(!isTransactionalSqlDatabase(owner))throw new ApiError(503,'CALENDAR_TRANSACTION_REQUIRED','Calendar requires its complete owned Holding transaction.');
 const mode=await appsPackageEnforcementMode();if(mode==='disabled')return owner.transaction(run);
 try{return await owner.transaction(async database=>{
  await calendarManualSourceReadLocks(database,actor.companyId);
  const id='id'in input&&input.id?input.id:`calendar-${key}`,operation=`calendar.${input.action}`,receipt=await nativeWorkFirst(WP_RD_CALENDAR_COMMAND_RECEIPT,[key,actor.userId,operation,id,actor.companyId],database,actor.companyId),purpose=receipt?'history' as const:calendarCommandPurpose(input),scope={companyId:actor.companyId,capability:'work.calendar',purpose},guard=`calendar-purchase:${randomUUID()}`,boundary=(await primePurchaseBoundary(database,mode,guard,scope))!;
  await current(database,actor,guard,true);await ready(database,actor);await checkPurchasedCapability(database,mode,scope);await recordAuthority(database,actor,input,id,!!('id'in input&&input.id)||!!receipt);await runPurchaseBoundary(database,boundary.before);
  const result=await run(database);
  if(!result||typeof result!=='object'||!('id'in result)||typeof result.id!=='string'||!('version'in result)||typeof result.version!=='number')throw new ApiError(503,'CALENDAR_RESULT_REQUIRED','The normal Calendar owner acknowledgement is unavailable.');
  const resultId=result.id,ids=[...new Set([id,resultId])];
  // The original future split acknowledges the parent, while its actual child
  // keeps the normal calendar-command key identity and an independent version.
  if(input.action==='appointment.reschedule'&&input.scope==='future'&&input.occurrenceId){const child=`calendar-${key}`;if(!ids.includes(child)&&await nativeWorkFirst(WP_RD_CALENDAR_APPOINTMENT_EXISTS,[child,actor.companyId],database,actor.companyId))ids.push(child);}
  const completed=await Promise.all(ids.map(recordId=>image(database,actor.companyId,kind(input),recordId)));
  const queued=receipt?undefined:await captureCalendarReminderAuthority(database,actor,input,key,ids);
  if(await nativeWorkFirst<number>(kind(input)==='appointment'?WP_RD_CALENDAR_APPOINTMENT_VERSION:WP_RD_CALENDAR_ANNOUNCEMENT_VERSION,[resultId,actor.companyId],database,actor.companyId,'version')!==result.version&&!receipt)throw new ApiError(409,'CALENDAR_SOURCE_CHANGED','The original Calendar acknowledgement no longer matches its source.');
  await flushFinanceDeferredEffects(database);
  for(let i=0;i<ids.length;i++)if(!completed[i]||await image(database,actor.companyId,kind(input),ids[i])!==completed[i])throw new ApiError(409,'CALENDAR_SOURCE_CHANGED','The completed Calendar source changed during deferred effects.');
  await current(database,actor,guard,true);await ready(database,actor);await recordAuthority(database,actor,input,resultId,true);if(queued)await requireQueuedAccountAuthority(database,queued);const results=await runPurchaseBoundary(database,[...boundary.after,await nativeClearCommandAssertions(database, actor.companyId, guard)]);boundary.observe?.(results);return result;
 });}catch(error){throw purchaseCommandFailure(error)??error;}
}
