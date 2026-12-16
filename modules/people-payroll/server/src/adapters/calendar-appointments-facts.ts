import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
export function calendarAppointmentsPeoplePayrollFacts(db: SqlDatabase) {
    return { read7: (facts: {
            value1: string;
            value2: string;
            value3: number;
            value4: string;
            value5: number;
        }) => {
            return nativePeoplePayrollReadAll<Record<string, unknown>>('people_payroll_rd_calendar_absence_witness', [facts.value1, facts.value2, facts.value3, facts.value4, facts.value5, facts.value4], db).then(result=>result.results[0]??null);
        } };
}
