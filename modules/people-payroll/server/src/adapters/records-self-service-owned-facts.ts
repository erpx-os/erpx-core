import { peoplePackageEnforcementMode } from "@erpx/commercial-server/adapters/development-package-enforcement";
import { nativePeoplePayrollReadAll } from "./native-people-payroll-read";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import "server-only";
export function SelfServicePeoplePayrollOwnedFacts(database: SqlDatabase) {
    return { async readSelfServiceSummarySources(companyId: string, engagement_id: string, now: number) {
            return (await nativePeoplePayrollReadAll<{
                id: string;
                name: string;
                local_date: string;
                start_time: string;
                end_time: string;
                starts_at: number;
                ends_at: number;
                timezone: string;
            }>(await peoplePackageEnforcementMode() === 'enforced' ? 'people_payroll_rd_records_self_service_summary_enforced' : 'people_payroll_rd_records_self_service_summary_open', [companyId, engagement_id, now], database)).results[0] ?? null;
        } };
}
