import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { type TaskDetail } from '@erpx/operations-server/public/staff-tasks-contract';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
export function StaffTasksPeoplePayrollFacts(database: SqlDatabase) {
    return { readTaskDetailDelegationHistory(companyId: string, id: string) {
            return nativePeoplePayrollReadAll<TaskDetail["delegationHistory"][number]>('people_payroll_rd_operations_staff_task_delegation_history', [companyId, id], database);
        } };
}
