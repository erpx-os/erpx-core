import {PP_RD15_PEOPLE_SNAPSHOT_SQL} from './pp-read-tail-r15-sources';
import {ppRd45EngagementProjection} from './pp-read-tail-r45-sources';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {benefitActivePerson, benefitReadImage, benefitSourceWitness} from './pp-read-tail-r69-native';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE} from './pp-lock-tail-r68-native';
/** Benefits leases these included worker references before the first command
 * snapshot. It does not require a separate People-directory purchase. */
export function benefitPeopleSourceLocks(database:SqlDatabase){return [nativePpLock(PP_LOCK_TABLE_BENEFITS_PEOPLE_SOURCE,[]).withContext({db:database})];}

/** Closed minimal relations for the original Benefits sensitive-file policy. */
export const benefitAttachmentPeopleSources={
 people:PP_RD15_PEOPLE_SNAPSHOT_SQL,
 engagements:ppRd45EngagementProjection("id,person_id,company_id,branch_id,department_id,status,version,start_date"),
} as const;

/** Complete point facts stay inside the Benefits private read transaction.
 * Included worker references do not confer People-directory access. */
export function benefitAttachmentPeopleReadImage(database:SqlDatabase,companyId:string,personId:string|null,userId:string){
 return benefitReadImage(database,companyId,personId,userId);
}
