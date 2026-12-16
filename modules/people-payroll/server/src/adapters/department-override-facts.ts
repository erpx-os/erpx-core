import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import "server-only";
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
const versionKinds={expense:'people_payroll_rd_department_override_expense_version',leave:'people_payroll_rd_department_override_leave_version',overtime:'people_payroll_rd_department_override_overtime_version'} as const;
export async function departmentOverrideRecordVersion(db:SqlDatabase,companyId:string,kind:keyof typeof versionKinds,id:string){return (await nativePeoplePayrollReadAll<{version:number}>(versionKinds[kind],[id,companyId],db)).results[0]?.version??null;}
export async function departmentOverrideApproverName(db:SqlDatabase,companyId:string,id:string){return (await nativePeoplePayrollReadAll<{legal_name:string}>('people_payroll_rd_department_override_approver_name',[companyId,id],db)).results[0]?.legal_name??null;}
export async function departmentOverrideOvertimeState(db:SqlDatabase,companyId:string,id:string){return (await nativePeoplePayrollReadAll<{state:string}>('people_payroll_rd_department_override_overtime_state',[id,companyId],db)).results[0]?.state??null;}
