import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { peoplePackageEnforcementMode } from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativePeoplePayrollReadAll} from './native-people-payroll-read';
export function calendarRosterPeoplePayrollFacts(db: SqlDatabase) {
    return { read1: async (facts: {
            value1: string;
            value2: string;
            value3: boolean;
            value4: number;
            value5: number;
            value6: string | null;
            value7: string;
            value8: number;
        }) => {
            return nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                local_date: string;
                starts_at: number;
                ends_at: number;
                capacity: number;
                version: number;
                week_id: string;
                week_start: string;
                timezone: string;
                state: string;
                department_id: string;
                branch_id: string | null;
                owner_name: string;
            }>(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_roster_shifts_enforced':'people_payroll_rd_roster_shifts_open',[facts.value1, facts.value2, facts.value3, facts.value4, facts.value5, facts.value6, facts.value6, facts.value7, facts.value7, facts.value7, facts.value8],db).then(result => result.results);
        },
        read2: async (facts: {
            value1: string;
        }) => nativePeoplePayrollReadAll<{
            shift_id: string;
            id: string;
            name: string;
        }>(await peoplePackageEnforcementMode()==='enforced'?'people_payroll_rd_roster_assignments_enforced':'people_payroll_rd_roster_assignments_open',[facts.value1],db).then(result => result.results) };
}
