import type { ClearanceKind } from "@erpx/people-payroll-ui/lib/retirement";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function calendarLifecyclePeoplePayrollFacts(db: SqlDatabase) {
    return { read1: (facts: {
            value1: string;
            value2: string;
            value3: string;
            value4: boolean;
            value5: string;
            value6: string;
            value7: string | null;
            value8: boolean;
            value9: string;
            value10: number;
        }) => {
            return nativePeoplePayrollReadAll<{
                id: string;
                title: string;
                kind: string;
                own_assignee: boolean;
                clearance_type: ClearanceKind | null;
                status: string;
                version: number;
                due_date: string | null;
                responsibility: string;
                privileged: boolean;
                assignee_id: string | null;
                assignee_name: string | null;
                completed_by: string | null;
                completed_at: number | null;
                case_id: string | null;
                person_id: string | null;
                person_name: string | null;
                branch_id: string | null;
                department_id: string | null;
            }>('people_payroll_rd_calendar_lifecycle_tasks',[facts.value1, facts.value2, facts.value3, facts.value4, facts.value1, facts.value5, facts.value6, facts.value6, facts.value7, facts.value7, facts.value1, facts.value8, facts.value9, facts.value9, facts.value9, facts.value10],db).then(result => result.results);
        },
        read2: (facts: {
            value1: string;
            value2: string;
            value3: number;
            value4: number;
            value5: string;
            value6: string;
            value7: string | null;
            value8: string;
            value9: number;
        }) => {
            return nativePeoplePayrollReadAll<{
                id: string;
                kind: string;
                status: string;
                version: number;
                effective_at: number;
                last_day: string | null;
                departure_reason: string;
                timezone: string;
                person_id: string;
                person_name: string;
                branch_id: string | null;
                department_id: string | null;
                cutoff_at: number | null;
                directory_at: number | null;
                restored_at: number | null;
            }>('people_payroll_rd_calendar_lifecycle_cases',[facts.value1, facts.value2, facts.value3, facts.value4, facts.value5, facts.value6, facts.value3, facts.value4, facts.value3, facts.value4, facts.value7, facts.value7, facts.value8, facts.value8, facts.value9],db).then(result => result.results);
        } };
}
