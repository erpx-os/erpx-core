import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import "server-only";
import { nativePeopleBatchA } from '@erpx/collaboration-server/public/native/native-people-batch-a';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function leaveEmployeeFacts(database: SqlDatabase) {
    return { readSaveSelfServiceLeaveEmployee(person_id: string, companyId: string) {
            return nativePeoplePayrollReadAll<{
                id: string;
            }>('people_payroll_rd_operations_leave_self_service_employee', [person_id, companyId], database).then(result=>result.results[0]??null);
        },
        stageSaveSelfServiceLeaveEffect(employeeId: string, person_id: string, companyId: string, value: string, department_id: string | null, legal_name: string, now: number) { return nativePeopleBatchA(database).employee({employeeId,personId:person_id,companyId,branch:value,department:department_id,legalName:legal_name,now}); } };
}
