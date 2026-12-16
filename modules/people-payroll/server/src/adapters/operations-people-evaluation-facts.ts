import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
export function peopleEvaluationOperationsFacts(database: SqlDatabase) { return { readValidateEvaluationRolePeriodHistory(companyId: string, id: string) { return nativePeoplePayrollReadAll<{
        before_json: string;
        after_json: string;
        created_at: number;
    }>('people_payroll_rd_operations_people_evaluation_role_period_history', [companyId, id], database); } }; }
