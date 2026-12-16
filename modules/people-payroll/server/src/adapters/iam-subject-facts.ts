import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
export async function internalAccessPeople(database: SqlDatabase, companyId: string) {
  return (await nativePeoplePayrollReadAll<{personId:string;name:string;email:string;userId:string|null;departmentId:string|null;status:string}>('people_payroll_rd_iam_subject_facts', [companyId], database)).results;
}
