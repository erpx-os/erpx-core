import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export async function memberProfileWork(write:SqlDatabase,userId:string){
    return (await nativePeoplePayrollReadAll<{company_name:string;job_title:string|null}>('people_payroll_rd_profile_work_member',[userId,userId],write)).results;
}
