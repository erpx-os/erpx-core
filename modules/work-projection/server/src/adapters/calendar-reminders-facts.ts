import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/work-projection-server/public/calendar/reminders";
import {appsPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {readOccurrenceResponse,readOccurrenceException,readMovedOccurrences} from "./calendar-availability-facts";
import {nativeOwnerWrite,nativeOwnerWriteRow} from "./native-owner-write";
import {nativeWorkAll,WP_RD_CALENDAR_REMINDER_CANDIDATES,WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED,WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD} from "./native-work-plan";
export function calendarRemindersWorkProjectionFacts(db:SqlDatabase){return {read1:async(facts:{value1:number;value2:number;value3:string;})=>{
      if(await appsPackageEnforcementMode()!=='enforced')return nativeWorkAll<Row>(WP_RD_CALENDAR_REMINDER_CANDIDATES,[facts.value1,facts.value2,facts.value3],db);
      return nativeWorkAll<Row>(process.env.NODE_ENV==='production'?WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED_PROD:WP_RD_CALENDAR_REMINDER_CANDIDATES_ENFORCED,[facts.value1,facts.value2,facts.value3],db);
      },
read2:(facts:{value1:string;value2:string;})=>readMovedOccurrences(db,facts),
read3:(facts:{value1:string;value2:string;value3:string;})=>readOccurrenceException(db,facts),
read4:(facts:{value1:string;value2:string;value3:string;value4:string;})=>readOccurrenceResponse(facts),
// Both writes execute in the native Work axum command. The inert placeholder
// keeps caller batches structurally identical; no SQL remains in TypeScript.
write5:async(facts:{value1:string;value2:string;value3:string;value4:string;value5:number;})=>nativeOwnerWrite('wp_reminder_delivery_upsert',[facts.value1,facts.value2,facts.value3,facts.value4,facts.value5],`wp-reminder-5:${facts.value2}:${facts.value3}:${facts.value4}`,{companyId:facts.value1}),
read6:async(facts:{value1:number;value2:string;value3:string;value4:string;value5:number;})=>nativeOwnerWriteRow('wp_reminder_delivery_claim',[facts.value1,facts.value2,facts.value3,facts.value4,facts.value5],`wp-reminder-6:${facts.value2}:${facts.value3}:${facts.value4}:${facts.value5}`,{companyId:facts.value2})};}
