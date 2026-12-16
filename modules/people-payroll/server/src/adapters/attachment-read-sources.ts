import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {workforceSourceReadLocks} from '@erpx/people-payroll-server/adapters/workforce-purchases';
import {nativePpLock} from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import {PP_LOCK_ATTACHMENT_READ_SOURCES} from './pp-lock-tail-r68-native';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
/** Actual registered People/Payroll owners. Roster has no private File target;
 * ordinary leave evidence already belongs to its separate native reader. */
const peopleAttachmentReadTables={hr_person:'hr_people',hr_evaluation_assessment:'hr_evaluation_assessments',people_lifecycle_case:'people_lifecycle_cases',people_clearance_task:'people_preparation_tasks',payroll_run:'hr_payroll_runs',payroll_advance:'hr_payroll_advances',payroll_final_pay:'hr_payroll_final_pay_preparations',overtime_request:'overtime_requests',time_entry:'hr_time_entries',people_provision_operation:'people_provision_operations'} as const;
type PeopleAttachmentReadTarget=keyof typeof peopleAttachmentReadTables;
export function isPeopleAttachmentReadTarget(value:string):value is PeopleAttachmentReadTarget{return Object.hasOwn(peopleAttachmentReadTables,value);}
/** Query-free native writer leases precede File/IAM and Company advisory
 * reads. These sources contain no fabricated product or caller role grant. */
export function peopleAttachmentReadSourceLocks(database:SqlDatabase){return [...workforceSourceReadLocks(database),nativePpLock(PP_LOCK_ATTACHMENT_READ_SOURCES,[]).withContext({db:database})];}
const sourceKinds:Record<PeopleAttachmentReadTarget,string>={hr_person:'people_payroll_rd_attachment_read_hr_person',hr_evaluation_assessment:'people_payroll_rd_attachment_read_hr_evaluation_assessment',people_lifecycle_case:'people_payroll_rd_attachment_read_people_lifecycle_case',people_clearance_task:'people_payroll_rd_attachment_read_people_clearance_task',payroll_run:'people_payroll_rd_attachment_read_payroll_run',payroll_advance:'people_payroll_rd_attachment_read_payroll_advance',payroll_final_pay:'people_payroll_rd_attachment_read_payroll_final_pay',overtime_request:'people_payroll_rd_attachment_read_overtime_request',time_entry:'people_payroll_rd_attachment_read_time_entry',people_provision_operation:'people_payroll_rd_attachment_read_people_provision_operation'};
/** Full native row/child evidence stays private and is only compared inside
 * the original source-leased reader, after the normal Files policy decides. */
export function peopleAttachmentReadSourceImage(database:SqlDatabase,companyId:string,type:PeopleAttachmentReadTarget,id:string){return nativePeoplePayrollReadAll<{image:string}>(sourceKinds[type],[id,companyId],database).then(result=>result.results[0]?.image??null);}