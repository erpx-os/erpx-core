import 'server-only';
import {createHash} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedAccountAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import {calendarCommandsIdentityAccessFacts} from '@erpx/identity-access-server/public/calendar-commands-facts';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {CalendarCommand} from '@erpx/work-projection-server/public/rules/calendar-domain';
import { nativeOwnerWrite, nativeOwnerWriteRow } from "../native-owner-write";
import { nativeWorkAll, nativeWorkFirst, WP_RD_CALENDAR_APPOINTMENT_VERSION, WP_RD_CALENDAR_REMINDER_CONFIGURATION, WP_RD_CALENDAR_REMINDER_RECIPIENT, WP_RD_CALENDAR_REMINDER_RECIPIENTS } from "../native-work-plan";
const hash=(value:string)=>createHash('sha256').update(value).digest('hex');
type CalendarReminderAuthorization={command_id:string;appointment_id:string;recipient_id:string;company_id:string;actor_id:string;assignment_id:string;authority_json:string;source_hash:string;source_version:number;action:'appointment.save'|'appointment.reschedule'|'appointment.reminder.set'};
export function calendarAppointmentVersion(database:SqlDatabase,id:string,companyId:string){return nativeWorkFirst<number>(WP_RD_CALENDAR_APPOINTMENT_VERSION,[id,companyId],database,companyId,'version');}
export async function calendarReminderConfiguration(database:SqlDatabase,companyId:string,id:string,userId:string){return nativeWorkFirst<string>(WP_RD_CALENDAR_REMINDER_CONFIGURATION,[id,companyId,userId],database,companyId,'image');}
function snapshot(actor:WorkContext){const {holdingId,holdingSlug,holdingName,companyId,branchId,departmentId,userId,assignmentId,role,authority,iam,name,email,scope,assignmentScope,inherited,modules}=actor;return {holdingId,holdingSlug,holdingName,companyId,branchId,departmentId,userId,assignmentId,role,authority,iam,name,email,scope,assignmentScope,inherited,modules,assignments:[],workspaces:[]};}
/** Only a normal successful owner command captures its actual acting context.
 * Legacy schedules and exact receipt replay receive no inferred principal. */
export async function captureCalendarReminderAuthority(database:SqlDatabase,actor:WorkContext,input:CalendarCommand,key:string,ids:string[]){
 if(input.action!=='appointment.save'&&input.action!=='appointment.reschedule'&&!(input.action==='appointment.reminder.set'&&input.minutes!==null))return;
 const bound=await requireQueuedAccountAuthority(database,actor);
 for(const id of ids){const single=input.action==='appointment.reminder.set',recipients=(await nativeWorkAll<{user_id:string;version:number}>(single?WP_RD_CALENDAR_REMINDER_RECIPIENT:WP_RD_CALENDAR_REMINDER_RECIPIENTS,single?[id,actor.companyId,actor.userId]:[id,actor.companyId],database,actor.companyId)).results;
  for(const recipient of recipients){const image=await calendarReminderConfiguration(database,actor.companyId,id,recipient.user_id);if(!image)throw new ApiError(409,'CALENDAR_REMINDER_SOURCE_CHANGED','The exact reminder configuration is unavailable.');await nativeOwnerWrite('wp_reminder_authorization_insert',[
    key,id,recipient.user_id,actor.companyId,actor.userId,actor.assignmentId,input.action,
    JSON.stringify(snapshot(bound)),hash(image),recipient.version,Date.now(),
  ],`wp-reminder-auth:${key}:${id}:${recipient.user_id}`,{companyId:actor.companyId});}
 }
 return bound;
}
export async function requireCalendarReminderBinding(database:SqlDatabase,row:CalendarReminderAuthorization,image:string){
 const actor:WorkContext=JSON.parse(row.authority_json),key=hash(JSON.stringify([row.command_id,row.company_id,row.appointment_id,row.source_version]));
 if(actor.userId!==row.actor_id||actor.assignmentId!==row.assignment_id||actor.companyId!==row.company_id||row.source_hash!==hash(image)||!await nativeOwnerWriteRow('wp_cal_reminder_receipt_read',[row.command_id,row.actor_id,`calendar.${row.action}`,row.company_id,row.appointment_id,row.appointment_id,row.appointment_id,row.source_version],`wp-reminder-receipt:${key}`,{companyId:row.company_id}))throw new ApiError(409,'CALENDAR_REMINDER_SOURCE_CHANGED','The original reminder command and configuration no longer match.');
  const sourceVersion=await calendarAppointmentVersion(database,row.appointment_id,row.company_id);
 if(!sourceVersion||sourceVersion<row.source_version||(await nativeOwnerWriteRow<{versions:number}>('wp_cal_reminder_history_read',[row.company_id,row.appointment_id,row.source_version,sourceVersion],`wp-reminder-history:${key}`,{companyId:row.company_id}))?.versions!==sourceVersion-row.source_version)throw new ApiError(409,'CALENDAR_REMINDER_SOURCE_CHANGED','The current Calendar version has no contiguous original command history.');
 const recipient=await calendarCommandsIdentityAccessFacts(database).read28({value1:row.company_id,value2:[row.recipient_id],value3:Date.now()});if(recipient.results.length!==1)throw new ApiError(403,'CALENDAR_REMINDER_RECIPIENT_CHANGED','The original reminder recipient is no longer active.');
 return requireQueuedAccountAuthority(database,actor);
}
/* The candidate scope exists only in the native registry's enforced
 * reminder-candidate plans; no TypeScript copy remains. */
