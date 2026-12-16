import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export async function organizationDraftLifecycleCases(db:SqlDatabase,companyId:string){return (await nativePeoplePayrollReadAll<{id:string;engagement_id:string;person_id:string;workflow:string;status:string;version:number;definition:{positionId?:string}}>('people_payroll_rd_organization_draft_lifecycle_cases',[companyId],db)).results;}
export async function organizationDraftLeaveAssignments(db:SqlDatabase,companyId:string){return (await nativePeoplePayrollReadAll<{engagement_id:string}&Record<string,unknown>>('people_payroll_rd_organization_draft_leave_assignments',[companyId],db)).results;}
