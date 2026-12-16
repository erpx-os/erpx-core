import {peoplePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkRow} from "@erpx/work-projection-ui/lib/work-queue";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function workReadPeoplePayrollFacts(db:SqlDatabase){return {pendingLeave:async(facts:{companyId:string;})=>nativePeoplePayrollReadAll<{id:string}>(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_work_pending_leave_enforced':'people_payroll_rd_work_pending_leave_open',[facts.companyId],db),
visibleLeave:async(facts:{companyId:string;userId:string;assignmentId:string;})=>nativePeoplePayrollReadAll<WorkRow>(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_work_visible_leave_enforced':'people_payroll_rd_work_visible_leave_open',[facts.companyId,facts.userId,facts.userId,facts.userId,facts.assignmentId,facts.userId,facts.assignmentId],db)};}
